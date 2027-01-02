# Explicit User Request Ledger

What the user asked for, in the user's terms: what holds now, and, where the user changed their
mind, both statements in order. How this ledger is kept is in `docs/specs/meta/requirements.md`.
Sections match the files in `docs/specs/`, where each entry's words are quoted with their source.

## Product

- On 2027-01-02, the user asked to complete the 29er Next migration and verify it on both devices:

  > Fix the missing APIs in fava2 itself, then finish the 29er Next port. Remove NMP entirely so the two libraries don’t need to coexist, and verify the app on iPhone and Mac. Use poteto mode and goal

  The user followed up:

  > Ensure that the work particularly the work done on fava2 is interrogated via pstack to ensure it’s properly done and narrow enough and cohesive with the rest of the design and idiomatic, etc

  Codex session `01a2d6e2-6e67-7f12-a7ef-d962941d5351`.

- On 2026-10-25, about the external `nostr` crate (pinned `=0.45.3`), the user decided that fava2
  owns Nostr's values itself and does not depend on that crate:

  > I think we should not use any of it and gain the flexibility of owning all of this without conversions -- plan it out

  Current conversation; exact session and UTC time unavailable. This changes the earlier state in
  which every crate used `nostr` types.

- Plan reactions on the same day, answering the agent's plan for the owned values. On signing,
  the user said:

  > signing should be an explicit .sign() action imo and event builder shouldn't be involved imo; it should be fava.sign(raw_event) and use the raw_event.pubkey to get the fava signer

  The signer choice was changed on 2026-10-27 (see fava-signer).

  On naming, the user said:

  > don't call it .custom_created_at -- just .created_at(<val>)

  On tests, the user said:

  > tests should use fava-signer-local to sign their shit, yes. And introducing a different signing pathway via `Keys` is not good; things should always sign in the intended way via fava.sign(....)

  An agent noted that tests which sign through `fava.sign` become asynchronous; the user answered
  "ok, I think that's fine". Current conversation; exact session and UTC time unavailable.

- On 2026-10-23, the user requested cleanup and README proposals for the remaining architecture
  work. Points 2 and 3 request reviewed proposals before implementation:

  > 1. finish cleaning up CacheReads and anything else that still needs updating/cleaning up
  > 1.1. either ask me or resolve the inconsistency of publication persistence.
  >
  > 2. complete work of removing relay registry inside fava. Start by propsing a README.md for that crate per $write-readme -- before completing have a subagent re-review it to ensure that it makes logical sense, that it's not a stupid idea, that it's properly SRP and well designed and that it doesn't make any dogmatic/unjustified design decisions, as well as that the readme is written in the proper way and not that it accumulates garbage, useless paragraphs/sentences, etc.
  >
  > 3. Yes, one async signing operation; we might revisit this in the future but for now a single async signing. Same approach: update the relevant crates README with the proposals per $write-readme and do the same subagent re-review as for point 2.

  Current Codex conversation; exact UTC message time and session attribution unavailable.

- On 2026-10-22: “agents keep referring to events as "event bodies"... I absolutely hate it;
  where the fuck is this "body" word coming from; I want to fucking obliterate it”.
- Later on 2026-10-22, the user further rejected the terminology and gave an illustrative shape:

  > "relay facts" is another stupid fucking bullshit term
  >
  > EventRecord having "content" as the property that holds the fucking event... also insanely stupid; how on earth is that not just called "event"???
  >
  > EventWithRelay { event: FavaEvent, relay, seen_at: timestamp }
  >
  > or something like that

  The shape was an illustration. On 2026-10-23 the user said the cache needs no seen-at time and
  keeps only the relays that accepted or showed an event (see fava-publications), so the
  illustrative `seen_at` does not hold.

- On 2026-10-22 the user ordered event counting removed from the whole product: “complete delete
  the event counting `count` code from everywhere, like fava, fava-events, etc etc shouldn't
  support .count({ some filter ... }) -- I don't want to have support for that yet, so delete from
  docs, specs, readme, structs, code, etc etc etc”. No `count` exists on `Fava`, the event store,
  fava-observations or a relay (NIP-45 `COUNT`). This changes the earlier rulings to keep
  `count()` (2026-09-11, 2026-09-12, 2026-10-10) and the want for a reactive count over any
  filter (2026-06-28): counting is not wanted yet.
- fava2 is a new Rust Nostr library, started 2026-09-03 as a blank repository beside Fava (Rust,
  Bazel, "only a hello world"), to rewrite the earlier libraries (NMP, Fava) "from a complete MVP
  standpoint, only focusing on what I wanna be able to do as a consumer of the fucking API". Its
  requirements are written from an app builder's perspective.
- The whole point is that building a client with fava is a good developer experience; a blocker is a
  reason to stop and fix fava, not to build machinery around it or bend the app to it (see
  End-to-end apps). A design that pushes responsibility to the app is not acceptable (2026-09-03).
- The library is designed for what is right for all apps, never for a single app such as Mosaico; an
  app's wish to use something does not bend the soundness of the architecture (2026-07-26,
  2026-07-28: "you shouldn't design about what mosaico does!", "prioritize around what's RIGHT for
  all apps").
- Mosaico MVP, change of direction: the user first asked for an MVP that satisfies Mosaico's
  requirements: one relay, NIP-29 support, several keys signing events, no NIP-42, reactive queries
  (2026-09-03). On 2026-09-06 the user asked to remove "the mosaico mvp part (any mention of mosaico
  should be removed)" from the architecture. The later holds: that list does not scope fava2, and
  none of its items (one relay, no NIP-42) is a requirement because of it.
- The user asked for a document exploring "the full range of what a normal nostr application would
  use": local-first, dynamic routing, simple groups, publishing, reposting, quoting,
  following/unfollowing, relays requiring authentication, reactive queries, switching accounts
  (2026-09-07).
- On 2026-10-07 the user asked: "I want fava2 to be possible to be used to also CREATE relays, similar to how khatru and other libraries -- perform some research and jot down notes into a $pad to we can $hash-out".
- The user clarified the same day: "let's start high level in terms of requirements of what fava should provide as public facing UX, the goal is not to create a completely separate product but rather for fava2 to align itself more with providing a robust set of primitives that are so composable that even a relay can be created without rearchitecting things explicitly to support that goal but rather to make fava less coupled with the intent of creating clients exclusively". This broadens the client-focused direction above.
- The research is broader than Khatru: "don't only research khatru, research other nostr libraries/frameworks that can be used to create relays" (2026-10-07).
- On 2026-12-03 (current session; exact UTC time unavailable), answering an agent's relay-building
  assessment, the user selected Option B: a thin Rust-only relay-serving library
  (`fava-relay-server`) composed over `fava2`'s shared primitives and `fava-event-store`, targeting
  personal and custom programmable relays plus in-repo dogfooding in `fava2`'s E2E tests and REPL
  (replacing `nostr-rs-relay`), covering NIP-01, NIP-11, server-side NIP-42 `AUTH`, and write/read
  policy hooks. This settles the 2026-10-07 relay-building requirements discussion above.
- On 2026-12-05 (current session; exact UTC time unavailable), answering an agent's proposal to
  hand-roll HTTP/1.1 parsing (`httparse`) rather than adding an HTTP server dependency for
  `fava-relay-server`, the user said:

  > 3. I would rather not hand roll http support; I would rather have a new depedency instead

- On 2026-12-05 (current session; exact UTC time unavailable), answering an agent's proposal to
  reject unknown non-`#` filter keys when decoding wire filters, the user said:

  > 4. I would prefer to not have to allow/reject any filter -- if there's no reason to have that validation of whether the filter received something known or not, then just dont validate it. If there's something beyond too-eager, validate-things-just-in-case, then I'm ok if for now we can't support unknwon filters. But we'd need to revisit that because supporting unknown filters would be good.

  This applies the validation rule below ("Rather under validate than over validate. Always") to
  wire filter decoding: unknown non-`#` filter keys are ignored rather than rejected, with
  supporting unknown/custom filter fields noted to revisit later.
- Platforms: while rewriting NMP the user said to focus only on Rust and let Swift/Kotlin break, and
  to "even consider completely deleting all ffi/swift/kotlin code" so it can come back in pieces
  (2026-08-19), and on the same day: "I still want all the stuff, cross platform, delta based
  publishing" — the deletions were because the code was broken, "not because I dont want the
  features". On 2026-11-06 the user asked for Swift bindings and an iOS app (see Swift bindings).
- On 2026-11-11, Codex session `01a1cc37-4ddc-70a2-947f-43b1176405ba`, the user floated an
  alternative to a shared Rust core: "native code that has the same architectural concepts and
  mechanics", with shared BDD scenarios and contracts, where implementations "behave relatively
  similarly and only differ where a native approach is more idiomatic". This was an idea to
  research, not a decision to replace the current implementation. On 2026-11-15, in the same
  conversation, the user set the goal "perform the experiment", accepting the proposed bounded
  experiment: run the existing request-sharing scenarios in Rust and one additional native
  language, then carry a meaningful contract change through both implementations.
- Architecture: "favour state machines or some thing that makes state transition very explicit" and
  "favour signals over cross-domain knowledge"; the user asked, as a question, for local state with
  clear transitions and single ownership, strong primitives, "possibly state machines … with derived
  projections?", and growth without state and concerns leaking across domains (2026-09-03). The main
  thing the architecture protects is containment: no part can grow out of scope, and a part that
  goes wrong can be rewritten with "the poison … completely contained to that specific
  module/crate"; things are streams and signals, and an operation such as publishing knows only what
  it wants and proceeds when the rest of the system allows it, resuming without knowing what stopped
  it, for example once a relay accepts the authentication (2026-09-04, stated as a goal). The user
  has asked "like a million times" for state machines and signals (2026-09-01) and for signals,
  functional programming and locally consistent, clearly owned state over imperative code,
  "pragmatically, not dogmatically" (2026-08-19).
- Crates state what they need and react; they present and receive demands, manage their own state
  and signal readiness. A crate says "I need this" and "things react and propagate" (2026-09-09,
  2026-09-10). Directional, not literal.
- Single responsibility and composition: each crate concerns itself with what it does; higher-level
  crates compose on primitives and stay simple, and do not re-check signatures, ids or tag counts.
  The rule that a decoder decodes only its protocol, generalized to every crate, and how crates are
  drawn around concepts rather than NIP documents are in Protocols.
- Sharpening the above: a type must not enforce, in a roundabout way, business logic that belongs to
  one crate's own judgment. Example given: a cache's `save` taking a type that refuses an unsigned
  event bakes the cache's own eligibility rule into the type instead of leaving it to the cache, the
  same way the cache already excludes ephemeral events on its own, with no type enforcing it; by the
  same logic nobody would rename the type `VerifiedEventThatIsNotEphemeral` to add that rule either.
  Explicitly general, not only about that example: "don't think that this feedback applies only to
  this VerifiedEvent -- what I'm pointing at is that responsibilities need to be owned much more
  cleanly by the different crates" (2026-10-10 09:31 UTC, Pi session
  `01a11608-2203-76b7-adb6-4872f2b835b2`; see Boundaries, fava-events, fava-event-store, fava-signer and
  fava-publications for where this was found applying). The same message generalizes checking across
  boundaries, not only for one signer: "you keep trying to add WAY more pre-emptive checks across
  boundaries that needed! you should ALWAYS default to LESS checks, err on the side of NOT checking
  things rather than on pre-emptive checking/validating things" (same source; see Boundaries,
  fava-signer). The correction applies broadly: "Don't narrowly take all this feedback specifically to
  the areas I'm correcting; understand the underlying current because you are keeping WAY too much
  complexity that's absolutely no warranted at all! KISS!" (same source).
- Crates: neither one crate doing twenty things nor many crates that are "faking bullshit
  middle-manager shit"; the right balance, not splitting "out of dogma" (2026-08-15). Big crates
  mutating state everywhere should be broken into pieces that follow SRP; every time
  responsibilities moved out, bugs became obvious (2026-08-16, 2026-08-17). Idea, not settled: a
  crate that only defines a contract "sounds like a bit dogmatic" (2026-08-24); a split with only
  one implementation was questioned (2026-08-30).
- One way to do a thing: one way of signing, querying and publishing, exposed as primitives, with
  flexibility at the composite level (2026-08-19); "(almost) never be two ways of doing the same
  thing" (2026-09-03). Several "doors" to the same thing are wrong (2026-08-17, 2026-09-14).
  Anything that consumes events, routers included, uses the same subscriptions an app uses with no
  special code (2026-07-28, 2026-09-03, 2026-09-10). An agent proposed not carrying two sources of
  truth for one fact; the user agreed (2026-08-30).
- Exceptions are "almost always bad design coupling" and a tell of overcomplication (2026-07-26,
  2026-09-19); nothing is "sanctioned" because a document allowed a hack (2026-07-26, 2026-08-18).
- Simplicity: the smallest surface that covers most cases; less rigidity, surface, checks and
  machinery (2026-09-03); bias toward deleting and supporting less (2026-09-03); complexity and
  indirections must earn their keep, YAGNI over adapters and abstractions "just in case"
  (2026-08-13), and any complexity is "clearly stated and guarded and extremely earned"
  (2026-09-03); where a design forks the user wants both the proper and the simpler option
  (2026-08-18). Some hard things may be abstracted up front; most are not (2026-09-03). Guarantees
  and "fail safety" machinery are added only after asking the user whether they are worth it, with
  the context to decide (2026-08-18, 2026-09-10). Fewer lines of code is a side effect of better
  architecture, not the goal; line counts and pull-request counts are vanity metrics, and the goal
  is simplification, SRP and less coupling (2026-08-14, 2026-08-15).
- Design is holistic: if X makes Y awkward, that may mean X is not worth it or that a better design
  serves both; everything is flexible (2026-09-03). Gaps are filled by proactive research, including
  what libraries such as NDK, applesauce, Welshman and Quartz do; the user will not state everything
  (2026-09-03, 2026-09-12).
- Existing code, tests, docs and consumers have no bearing on what is right: something existing,
  being "not new", being a workspace member, or its current dependencies are no argument (2026-08-15
  to 2026-09-03, again 2026-09-10); current tests have "ZERO bearing on what is true and what is
  right" (2026-09-03).
- Validation: validate only what is strictly necessary — an event's signature matters, a malformed
  tag does not; code works with broken events, and editing keeps what it does not understand
  (2026-09-03). The user then loosened this: a validation or limitation may exist if it makes the
  design simpler, but not defensive programming that protects the library from the developer using
  it (2026-09-03). "Rather under validate than over validate. Always" (2026-09-02); no limits made
  up by agents ("4096 blah blah", a maximum number of tags), and bounds removed where possible: the
  user would rather have none and accepts one only if Rust requires it (2026-08-26); input from the
  app is not a threat (2026-08-24). No machinery to protect against bugs in internal code: "LET IT
  EXPLODE" (2026-08-15).
- Results report outcomes and do not interpret or label them. About an agent's first API
  exploration: "I really dislike the Loading/Ready/Incomplete states; we should just report
  outcomes, not interpret them / label them"; the user's example reports which relays sent EOSE,
  which are still being connected to and which refused the REQ (2026-09-07).
- Nothing polls: "if something polls or would be better if it polls, 99% of the time there's a
  better design to be had" (2026-09-03); a poll is a workaround (2026-08-17, 2026-09-01); remove any
  polling and any arbitrary limitation (2026-09-02).
- Local-first: it must be possible to publish offline; the event "becomes immediately visible (as
  unsigned if the signer is not yet available ...)" in matching observers, and publishing continues
  when online (2026-09-03). Offline-first is needed; protection against a failing disk is not, and
  the database is a cache (see fava-event-store).
- No backwards compatibility ("ZERO backwards compat concerns", 2026-07-26), no legacy, no schema
  preservation, no migrations, no legacy names or `_v1` suffixes (2026-07-26 to 2026-09-10). Until
  the user says otherwise the codebase has no database schema changes, legacy support or
  compatibility code of any kind (2026-09-06). A test that asserts old data is refused is itself
  compatibility (see Verification); whether an event store's schema check stays is not settled (see
  fava-event-store). The reason: there are no external consumers (2026-07-28, 2026-08-19, 2026-08-24,
  2026-09-06, 2026-09-10); but the user also said consumers do not matter either way — "clean design
  is always the north start regardless of whether there are consumers or not … breaking doesn't
  expire" (2026-09-03). Both reasons stand unreconciled.
- A library's callers are apps: having no external consumer is no reason to cut something
  (2026-08-19, see Protocols); "nothing in production calls" is meaningless for a library
  (2026-09-14); an unused public API gets an e2e app, not a deletion (see fava-event-store). A test is no
  reason to keep code (see Verification); dead code is always removed (see Miscellaneous).
- No feature flags for requested behavior: when asked about Mosaico's rules the user objected to
  requested work behind a flag such as "enable_bla_bla=1" ("I hate when sometimes agents add
  something I request behind a feature flag"); an agent agreed to make that explicit in the
  predecessor's development skill and the user said "ok, add it" (2026-08-13).
- Names are fundamental: good names for everything, with "nazi level of correcteness" (2026-09-03);
  names are "the best ROI" for spotting invented concepts and complexity, so every name is approved
  (2026-08-25); names and each crate's API get extra attention, "the absolute key" (2026-09-12).
  Never make up names (2026-09-08, see End-to-end apps). No generic names such as "state"
  (2026-08-23), nor "Evidence" (see Protocols); no repo jargon (2026-07-28); prefer Nostr vocabulary
  over Fava's own ("receipts") (2026-09-03); internal names leaking into the app are "signs of
  weakness" (2026-09-03); an app should be able to guess (an agent's principle, agreed 2026-09-03).
  No special vocabulary where existing types serve (2026-08-23). Idea, not settled: "maybe this is
  bikeshedding and we can just go with Routing* names?" (2026-08-23). Bech32 is only for people (see
  fava-signer).
- Name approval: the signing of names, Symbol Gate, and what holds now (see Verification).
- Naming audit: the user called `Core` obscure because it "can mean a million things", then
  asked to identify bad or generic names throughout the entire codebase and recommend improvements
  and simplification; code that can be simplified or removed is "a gain, not something to fight"
  (2026-10-01). The request is for recommendations.
- Naming pilot: the user reacted to a specific obscure symbol, then demanded a full review of
  every public symbol:

  > what on earth is "fava_event_model::ChangeSink" --- that name is insanely obscure; what the fuck is it?!??!?!?!?!
  >
  > review every fucking public symbol and make sure they don't have obscure, stupid, obtuse names; NAMING THINGS CORRECTLY IS FUNDAMENTAL!

  2026-10-18 15:15, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2`.
- Crate READMEs: the user asked for a README per crate explaining purpose, responsibilities and
  owned state, with code samples (2026-09-06); that samples are real code is in Verification. The
  earlier symbol lists in READMEs were removed (see Verification).
- No boilerplate on apps: minimal boilerplate and a great DSL, without hiding boilerplate in
  "standards" packages that take control from developers ("just moves the boilerplate from A to B.
  We still want developers in control", 2026-09-06, 2026-09-07); apps never need to know internal
  mechanisms such as a "materializer" (2026-08-29); if a router or anything else needs boilerplate
  to follow a subscription, subscriptions are fixed (see fava-subscriptions).
- Performance: concurrency and performance are weighed in every design (2026-09-03). The main
  measure and the matching algorithm are in fava-events; the competing SQLite store is in fava-event-store;
  the recent relay checks a subscription can accept are in fava-subscriptions (where they are
  kept is open in the user's words: "it might be fava-subscriptions. Might."), and the outbox
  router's LRU is in fava-routing.
- Keep things correct even when a defect has no visible effect (2026-08-15). The architecture must
  be exquisite before higher-level work builds on it (2026-09-09).
- The user's ideas are turned into idiomatic Rust and one cohesive design (2026-09-03, 2026-09-07);
  examples and sketches are illustrations (see Miscellaneous).
- An agent proposed renaming five owner types in the same way as `Events` → `FavaEvents`:
  `Accounts` → `FavaAccounts`, `Observations` → `FavaObservations`, `Publications` →
  `FavaPublications`, `Subscriptions` → `FavaSubscriptions` and `Routing` → `FavaRouting`. The user
  agreed:

  > fix them via subagents

  2026-10-21, current Codex conversation; exact session and time unavailable. The user's words
  authorize precisely those five mappings. They rename the Rust types only; behavior is unchanged
  and no alias keeps an old name.

## fava-event-builder

- On 2026-10-26, the user decided event construction belongs in its own crate and asked to start
  defining it with a README:

  > it should go to its own crate. fava-primitives owns making the id, fava-event-builder owns the DSL that finalizes into an event, something like
  >
  > let event_builder = EventBuilder::new()
  >   .kind(1000)
  >   .a_bunch_of_dsl_things()
  >
  > let event = event_builder.finalize(pubkey) => sets created_at (unless it was already provided via .created_at() DSL), pubkey and calls something to calculate the id of the event.
  >
  > also should be possible to do let event_builder = EventBuilder::from(<some-random-json>) which will be useful if for example the app wants to provide something for the user to like ltierally write any text in json format and parse that into an event builder, for example maybe
  >
  > let event_builder = EventBuilder::from({ content: 'hello world', created_at: 10000, tags: [ [ "hello" ] ] })
  > event_builder.finalize(<my-pubkey>) // this would fail saying that the event_builder doesn't have a required `kind`
  > event_builder.kind(1)
  > event_builder.finalize(pubkey) // this would set the pubkey and id
  >
  > start defining by writing its $write-readme

  Current Codex conversation; exact session and UTC message time unavailable. The API examples
  are illustrative.

- On 2026-10-26, the user corrected the agent's interpretation of JSON input:

  > EventBuilder::from shouldn't parse the json; it should just receive a json object -- is that possible in rust?

  Current Codex conversation; exact session and UTC message time unavailable.

- On 2026-10-27, after the JSON-object contract was defined, the user authorized implementing
  `fava-event-builder`:

  > do it

  Current Codex conversation; exact session and UTC message time unavailable.

- On 2026-10-27, the user asked for tagging support in the event builder:

  > add support on event builder to tag events and pubkeys correctly; should follow nip-10 tagging
  >
  > * 3xxxx events should get a and e tags
  > * events should p-tag the author of the event they are tagging
  > * we shouldn't duplicate the same tag
  > event.tag_event(alices_event) // adds e and p tag, if its replaceable also adds a
  > event.tag_pubkey(alice) // alice was already p-tagged before, we don't duplicate it
  >
  > or event.tag(["p", "alice"])
  > event.tag_pubkey(alice) // only one p-tag, tag_pubkey works but is essentially a noop
  >
  > we also want EventBuilder::reply(event) which should do proper tagging, including support for nip22 when the base event is a non-kind-1
  >
  > we also want event.content("hello %, checkout this article! %s and this nice event %s", alice, article, event)
  >
  > which would set the content appropriately, something like "hello nostr:nprofile1...., checkout this article! nostr:naddr1.... and this nice event nostr:nevent1..." and set the tagging accordingly like tagging alice, tagging the author of article and of event, "q" tagging for the article as well as "q" tagging the event -- read NIPs to make sure we have these tagging and structures correct according to the specs
  >
  > [all these things about event builder's tagging should be persisted as BDD of the event builder crate]

  2026-10-27, current Codex conversation; exact session and UTC message time unavailable. The
  code is illustrative syntax.

- On 2026-10-27, an agent offered Rust forms for the content call above, since Rust has no variadic
  methods. The form it recommended was a template macro with `{}` placeholders, closest to the
  requested call:
  `.content(content!("hello {}, checkout this article! {} and this nice event {}", alice, &article, &note)?)`.
  The user chose that form:

  > Template macro with `{}` placeholders (Recommended)

  2026-10-27, current Codex conversation, relayed by the orchestrating agent; exact session and UTC
  message time unavailable. The user's words are only the quoted choice. This settles the
  macro-with-`{}` shape of the content call; the earlier request's code stays illustrative syntax
  and the rest of the implementation is not part of the choice.

- On 2026-10-28, asked whether an e2e REPL script may assign to a finished event's public fields
  to build a tampered event, the user moved that into the event builder and asked that a draft
  can start from an existing event:

  > 2. editing an event's public fields; let's keep that to event builder; let's just make it possible for event builder to set any field, including id, sig, etc, so I can do:
  > $event = EventBuilder::from({ id: 'invalid-id', kind: 1 }).finalize(<pubkey>) -- since id is already set we skip it instead of computing the right id?
  > $event.verify() // would be false
  >
  > we should also make it possible for event builder to start from an existing event like:
  >
  > $event1 = <some way in which I get an event that came from a subscription>
  > $event2 = EventBuilder::from($event1).add_tag(["new-tag"]).finalize(<mypubkey>) --- ::from() here would get the event1's data, null id, sig, pubkey, and created_at, the rest stays the same; the finalized version would be a copy of the original event, adding the "new-tag" tag, etc

  Claude Code session `db811207-3f40-4f03-ae87-698c2e5b1d16`; exact UTC message time unavailable.
  The code is illustrative syntax. This changes the 2026-10-26 entry above in one respect: a
  field already set on the draft is kept, so `finalize` sets the pubkey and computes the id only
  when the draft has none (the creation time already worked this way).

- On 2026-11-02 the user asked for tag reads and tag removal on the event builder ("just fucking
  add them to event builder, ffs"), and agreed that its setters live once in a trait that wrappers
  such as a list implement, with list support kept out of the event builder itself (see
  fava-nip51 for his words and the proposal he agreed to).
- On 2026-11-02 (12:35 UTC, Claude Code session `7d04c8c2-9847-46b1-ab8c-cb7172c43e75`), an agent
  offered two namings for the new tag and content reads: B, rename the appending `tags(iter)`
  setter to `add_tags(iter)` so the reader is plain `tags()`; or keep the setters and call the
  readers `get_tags()`/`get_content()`. The user answered "I prefer option B".
- On 2026-12-04 (current session; exact UTC message time unavailable), seeing the trait name
  `fava-event-builder::Draft`, the user asked:

  > "fava-event-builder::Draft" ??? what's that?

  > whats the idiomatic rust way of naming something like this? BuildEvent or EventBuild sounds really confusing when something called EventBuilder exists imho

  An agent proposed renaming `Draft` (and its re-export `fava::Draft`) to `EventBuilderExt` and
  adding inherent forwarding methods on `EventBuilder` so plain `EventBuilder` callers need no extra
  trait import while typed wrappers inherit all `EventBuilder` methods through `EventBuilderExt`.
  The user agreed:

  > ok, lets go with that cleanest rust fit

  This changes the 2026-11-02 design where the trait was named `Draft` and `EventBuilder` had no
  inherent methods.
- On 2026-12-05 (17:38 UTC, Antigravity session `bd09f2b9-fa71-49fb-9960-3656d021cba5`), reviewing
  a proposal to restore `EventBuilder::repost`, tighten NIP-22 malformed-parent root propagation,
  and expose NIP-10/NIP-22 thread parsing with three types (`ThreadReference`, `ThreadRoot`,
  `ThreadParent`) plus `reply_filter`, the user agreed to proceed with defensive parsing and asked
  to review the redundant thread-parsing types:

  > thread parsing is useful; I'm surprise it requires so many different types and duplicated data; I leave it up to you to review if that makes sense or not.
  > defensive programming is good: events can carry any kind of crazy payloads so being a bit defensive on what we do and how we parse them is a good thing
  > go ahead

## fava-nip19

- On 2026-10-26, the user moved NIP-19 encoding out of `fava-primitives` and requested all
  encodings:

  > this should be implemented in fava-nip19, not on fava-primitives; and it should support ALL fucking encodings... not just a couple.... ffs

  Current Codex conversation; exact session and UTC time unavailable.
- On 2026-10-28 an agent showed the user that encoding an event as `nevent`/`naddr` means
  copying its fields into `Nip19::Nevent { id, relays, author, kind }` by hand. The user
  answered:

  > yes: Nip19::encode_event(&event, relays) -- Nip19::encode_event determines whether to use nevent1 or naddr1 (3xxxx kind), hence the name instead of Nip19::nevent()

  Claude Code session `db811207-3f40-4f03-ae87-698c2e5b1d16`; exact time unavailable.
- On 2026-10-28 an agent proposed `Nip19::encode_pubkey(&bob, relays)`, returning `npub1…` when
  `relays` is empty and `nprofile1…` otherwise, mirroring how `encode_event` picks its format. The
  user had first floated "maybe encode_event and encode_pubkey ? or $event.encode() and
  $bob.encode() ?" and declined the method form. The user answered:

  > yes, add encode_pubkey

  Claude Code session `db811207-3f40-4f03-ae87-698c2e5b1d16`; exact time unavailable.

## fava-nip49

- On 2026-10-27, the user asked how an app would use NIP-49 password-encrypted private keys with
  a local signer:

  > so an app would do what like
  >
  > let signer = LocalSigner::new(FavaNip49::decode("ncryptsec1....", "mypassword"))
  >
  > and then
  >
  > FavaNip49::encode(signer.private_key, "mypassword")
  >
  > something like that?

  The code is the user's illustration of the workflow, not settled names. An agent proposed a
  separate complete `fava-nip49` crate with ordinary signer composition; the user answered:

  > implement

  Current Codex conversation; exact session and UTC time unavailable.

## fava-nip51

- On 2026-11-02 (11:56 UTC, Claude Code session `7d04c8c2-9847-46b1-ab8c-cb7172c43e75`), the user
  asked for a list crate that list-based crates use as their primitive:

  > lets' design a list crate that other list-based crates can use as a primitive.
  >
  > lists are nip51.
  >
  > one kind that uses lists is kind simple groups lists, kind 10009.
  >
  > so, whenever we're ready for it, we would have a fava-simple-groups that, among implementing nip29 it would implement supporting reading/writing 10009 lists.
  >
  > so maybe it would have something like fava_simple_groups::List::new() that would be built ontop of fava-nip51's primitive, so that not all lists need to implement the same things over and over like .add_item(\<tag>, encrypted: bool) .remove_item(\<tag>).
  >
  > for example simple group lists is for listing either groups or relays, so fava-simple-groups' list might have .add_relay("\<relay>") .add_group("\<group-id>", "\<relay>")
  >
  > or for example fava-mutes would define a list struct with .mute_pubkey(\<pubkey>, encrypted: bool) which would use fava-nip51's .add_item(["p", \<pubkey>], encrypted), .unmute_pubkey
  >
  > these are just proposals; I expect you to refine it. Obviously fava-nip51 should be able to operate on any given event kind in case I want to come up with a list using some random event kind for example
  >
  > let event = fava_nip51::new().kind(12345).add_item(["p", \<pubkey>], false)
  >
  > fava.publish(event)
  >
  > and yes, I would imagine this stuff to be built on top of event builder so it inherits all the properties like finalize and whatever else it needs; is that possible?

  The code is the user's illustration, which he expects refined; he asked whether it can be built
  on the event builder. This changes the 2026-08-24 "there MUST NOT BE A NIP-51 CRATE" (see
  Protocols).

- On 2026-11-02 (12:22 UTC, same session), answering an agent's design that kept the list beside
  the event builder because the builder gave "no way to read or remove its tags":

  > "give no way to read or remove its tags." .... just fucking add them to event builder, ffs
  >
  > couldn't List inherit/extend EventBuilder, something like having its own finalize that does the relevant encryption if needed and then calls `super()` or something like that?
  >
  > the other option would be to simply have all this list support thing in the event builder itself

  The agent then proposed: tag and content reads and tag removal on the event builder; one trait
  in fava-event-builder holding every setter once, which the builder and any wrapper implement
  through one accessor; a fava-nip51 `List` holding a builder and its pending encrypted edits, with
  `add_item(tag, encrypted)`, `remove_item(tag, encrypted)` and its own async `finalize` that
  encrypts when needed and then finalizes the builder; typed lists wrapping `List` the same way;
  and list support kept out of the event builder itself. The user answered "I agree with all
  this" (12:26).

- On 2026-11-06 (relayed by the orchestrating Claude Code session; exact session and UTC time
  unavailable), once `fava.publish` took an event builder and a list was still finished with
  `List::finalize(signer)`:

  > fava.publish(mute_list) sounds like a good idea to me; any reason why its not?

  > perhaps for things that need encrypting we require using list.encrypt()? so like list.finalize() could check "do I need to encrypt anything?" so that only of if the encrypted part was modified of the event then we need to call upon list.encrypt()

  > yeah, the other option would be something like a chain like list.add_private_item(tag).remove_private_item(tag).... and that it must finish with .encrypt(signer) — I don't have a preference for either one; choose whatever makes most sense

- Later on 2026-11-06 (Claude Code session `9417d933-227f-4a70-a9e7-fac540112da7`; exact UTC
  times unavailable), the user moved decryption out of lists. This supersedes the chain chosen
  from the entry above (`PendingList` and `.encrypt(signer)` on a list):

  > adding/removing shouldn't decrypt anything; the list that comes in from() should be assumed to have the decrypted content right away; … it shouldn't be up to high level order components like List to own decrypting their underlying payload

  > once a payload has been decrypted, have the possibility of decrypting it once, store the decrypted payload

  > I'm inclined to think this deserves its own encryption-store with its own backing; some apps might choose to use device biometrics to open the decrypted stores

  > perhaps fava.encrypt() and fava.decrypt() could check if a encryption-store has been provided

  > what if event builder supports encryption itself? … finalize() // doesnt work because something wants to be encrypted but encrypt() wasnt used … that way List could just use this kind of thing internally too?

  > fava.publish wouldn't know about encryption itself, right? it would just try to finalize the event and event builder would bitch about it?

  > encrypting inside tags is probably yagni

  > add support for the encryption store with a simple fs adapter that simply stores in [store-path]/[encrypted-hash].raw the decrypted payloads -- KISS

  > we'll have other adapters, so let's put the fava-encryption-store-fs in crates/encryption-store/ directory

  The orchestrating session then put the outline to him: pending encryption in the event builder
  with `finalize` refusing until `encrypt`, `fava.decrypt` and `fava.encrypt`, lists built from
  decrypted events, an optional encryption store with an fs adapter. He answered "ok, go ahead".

## fava-live

- The user reported the REPL's CPU usage and its effect on the computer (2026-11-09 19:34 UTC,
  Codex session `01a1bf4c-f99c-7b10-b2fa-cb9a349b2dd8`):

  > 71792  fava-repl    299.7
  >
  > it's killing my ocmputer

- Queries are reactive: a feed whose input changes (the current account, the follow list, the kinds
  a user picks) changes by itself ("automatically recomputes"). The user asked this of NMP
  (2026-08-12, 2026-08-13), of the first fava (2026-08-24, 2026-08-30: "queries get automatically
  recompiled when the account switches"), and of fava2: "reactive queries" in the MVP (2026-09-03),
  "shouldn't all queries are reactive queries" (2026-09-06), and again on 2026-09-07 and 2026-09-10
  ("we still keep the "reactive queries" feature, though, right?").
- Composable queries, where one query's input is another query's result and the current pubkey, were
  made "very much for this kind of case" (2026-07-29, NMP); a query's result can feed a field of
  another query (2026-08-12).
- Reviewing an agent's draft product specification, the user said it was "completly missing the
  reactive queries stuff, which is super complex and long" (2026-09-03).
- The functionality comes from the underlying primitives; the follow/unfollow helpers "inherit it
  for free" (2026-08-12, NMP).
- The current account is "just another reactive value like the result of a subscription": both can
  change and both need their consumer to react (2026-09-04).
- In the first fava the user asked an agent to "use a reactive $current pubkey" in one example of a
  demand document (2026-08-24); an instruction for that example, not a standing rule.
- Naming: an agent proposed `current()` and `watch_current()` for an account's snapshot and live
  reference; the user preferred ".snapshot() vs .live()", and agreed with the agent's restatement
  that `snapshot()` reads once and `live()` follows changes (2026-09-06).
- Signals, in order: in the first fava an agent proposed a per-relay signal that carries the state,
  so a waiter wakes with the answer; the user agreed ("fucking of course", 2026-09-01). On
  2026-09-10 an agent explained that a signal only says "something changed" and whoever hears it
  reads the current value, so a derived value read at the moment of use never mixes two inputs from
  one source, and asked the user to confirm "Signals only say 'changed'; values are read fresh"; the
  user agreed ("that sounds good"). The user did not address the difference; the later agreement is
  what holds.
- Nothing polls, and state propagates through state machines and signals (see Product); "signals or
  other primitives" propagate side effects (2026-09-09).
- Idea, not settled: the output of a live query fed into another needs "more richness", "more like a
  map/reduce style?", because follow lists contain broken entries (2026-08-12, NMP).
- A query's result feeds a filter field (2026-11-03). The user asked whether this was supported:

  > do we support something like the original idea I had of doing like: fava.subscribe({ kinds:[1], authors: < { kinds:[3], authors: [current_pubkey} > }) where current_pubkey is a reactive value that holds the currently logged in user in fava (sub1) { kinds:[3], authors: ... } is a subscription that remains open and signals when it's value changes (sub2) { kinds:[1], authors: .... } is a subscription that reacts when the sub1 value changes so basically I would log in, a subscription starts and remains open pulling the kind:3 of that pubkey and mapping it to the p tags basically so sub2 is a kinds:[1] and authors has all the pubkeys tagged in the kind:3 retrieved

  and decided where it lives:

  > this should be something built at the primitive level, and fava-follows should just provide a nicer DSL on top of the primitive!!!
- In NMP the user recalled an agent keeping a non-closure way of reducing query output, the reason
  given being performance and "crossing the ffi thing I guess -- I don't know", and asked whether
  that held; an agent answered that the earlier decision still held, the new work extending it; the
  user agreed ("perfect 👍", 2026-08-12).
- The user found `Live` "boilerplaty" and asked why everything must name it, what making it
  omnipresent would cost, and whether what is reactive could be inferred (2026-09-15). Idea, not
  settled: inferring which filters are reactive, and `sub.eosed.await`-style direct access to EOSE.
- An agent offered combinators (`wait_until`, `wait_true`, `stream`) and `eosed()`/`relays()`
  accessors; the user declined: "no, we can keep the combinators thing out" (2026-09-15).
- Live relay sets were floated and then removed; the removal holds (see fava-scope).

## fava-signer

- An event is signed with the current account ("the active signer") unless the app names another;
  the app never has to supply the author itself (2026-07-28, 2026-08-12, 2026-08-17: "apps DO need
  to say "sign with this fucking signer"", with the current account as default: "nmp.follow(bob)
  (follow with the current account)"). Protocol crates do not decide the author; one underlying
  mechanism does (2026-08-17).
- An explicitly named signer or account is a public key internally, never an npub: bech32 is only
  for showing to or reading from a person (2026-07-28).
- Signing goes through one door, and there is one way of signing (2026-08-19).
- Which account signs, in order: on 2026-10-25 the user said signing is `fava.sign(raw_event)` and
  uses "the raw_event.pubkey to get the fava signer". On 2026-10-27 an agent's plan changed this,
  and the user directed that it be implemented: "A previous agent produced the plan below to
  accomplish the user's task. Implement the plan in a fresh context. Treat the plan as the source of
  user intent …" (current conversation; exact session and UTC time unavailable). The plan's signing
  section: the signing account comes from the scope only; no account in scope fails with a
  `NoAccount` error; a named account waits for its signer as before; selection never falls back to
  the event's author or to the current account; the signer requires the event's public key to match
  its own. This changes the 2026-10-25 rule and the earlier default of signing with the current
  account (2026-07-28, 2026-08-12, 2026-08-17).
- Signers are asynchronous and can take real time (2026-08-12). There can be different types of
  signers, each in its own crate; signers can take time to answer or be temporarily unavailable
  (2026-09-03).
- An account whose signer is unreachable is still known; its signer is "down", nothing more. Remote
  and hardware signers are no different in this ("runtime-attached" signers were rejected as made
  up, 2026-08-13). The user's API sketch (illustrative, "don't follow … too blindly") added a
  private-key signer, a remote bunker signer and a read-only account, removed one on logout, and
  switched accounts.
- Removing an account is one `remove()`; there is no separate "remove the signer but keep the key"
  operation (2026-08-13, rejecting an agent's proposal).
- A signer is usually stateless: a sent signing request gets a signature back or not; a signing
  request is ephemeral and is not kept or reattached across restarts (2026-08-18, 2026-09-04).
> 1. keep "account"
> 2. return the signature string, exclusively. Signers return signtures. that's it.

2026-10-14.

> it doesn't need to compare anything! that's not the role of accounts! doesnt need to verify the returned body, verify id nor signature! simply get the fucking signature and put it in the fucking event.

2026-10-14T09:29:59.200Z, Pad `c-720f36`.
- Publishing through a read-only session fails immediately (an agent asked; the user agreed,
  2026-09-07). An operation needing a capability the signer lacks, such as encryption, is refused at
  once (2026-08-13).
- The app must be able to know that an event is failing to be signed, such as when a remote signer
  is unreachable (2026-08-17). An event waiting for its signer stays visible with the right author
  (see fava-subscriptions); its placeholder signature is in fava-publications.
- "multiple keys signing events" was one item of the Mosaico MVP (2026-09-03), which the user
  removed on 2026-09-06; the later holds, so it is no requirement by itself (see Product). Several
  known accounts rest on the user's other words: switching between accounts (2026-08-13,
  2026-09-07).
- Account storage, in order: on 2026-08-12 the user proposed that apps save and restore a session
  payload through a callback NMP calls on every change, with optional database-backed sugar, and
  agreed to an agent's rule that session changes take effect only after the app's save succeeds. NMP
  must not overstep in how sensitive material is stored; that is the developer's choice
  (2026-08-12). On 2026-09-06 the user changed this: "storing account/session stuff in redb is
  retarded", apps provide whatever save/load they want. An agent proposed removing the account
  persistence crate and every session-payload API, keeping account persistence in the app; the user
  agreed ("do it", "apply it").
- Queries built on the current account follow an account switch (2026-08-13, 2026-08-30); the
  current account is a reactive value like any other (see fava-live). A switch should recompute
  only what depends on it: an unneeded recompute is still to be fixed (2026-08-15). An agent
  proposed that no selected account means no matching authors, never an unrestricted query; the user
  agreed (2026-09-06).
- A NIP-46 signer uses the same public subscribing and publishing as any app, nothing custom
  (2026-09-04).
- Naming the acting account: `.by(my_public_key)` on publish is "OBVIOUSLY completely unnecessary"
  for the current account (2026-08-25); builders do not pin an author, and publishing supplies it
  (2026-08-29: an agent asked how an authorless builder is finalized and the user chose "Only
  publish finalizes it"; 2026-08-31). How the account is named, from `.with_account` to `.scoped()`
  as the only way (2026-09-17), is in fava-scope. Not naming an account still means the current one.
- The account's use is signing and answering a relay's AUTH (2026-09-11); there is no `req_as` (see
  Authentication).
- The scope's account, in order: on 2026-09-17 (08:07) the user said the scope's account is not a
  `Current` placeholder and "should be a signer or a session". At 08:36, asked whether a new session
  should govern both signing and relay AUTH, the user said "don't change anything just because I use
  the wrong name like "Signer" or "Account"", only "the minimal possible change we can ship related
  to this scoped() thing". The later statement holds: the scope names an account, by its public key
  (2026-07-28: "internally it should be a pubkey"), and that is the account the AUTH policy receives
  (2026-09-11).
- Vocabulary, unresolved: the user dislikes "account" ("Keys are NOT accounts") and preferred
  sessions with login of a signer or a read-only key and a `withSession` DSL (2026-09-07; an agent
  proposed "sessions, not accounts" and the user said "converging too"). On 2026-09-17 the user
  asked not to rename anything because of the user's own wording; whether "account" gives way to
  "session" is not decided.
- Signers can have parts that are unavailable, for example no NIP-44 encryption, so per-capability
  checks such as ".can_<x>?" will be needed (2026-09-07). NIP-04 and NIP-44 encryption as a reusable
  primitive is in Protocols.
- A separate signing crate, in order: on 2026-09-10 the user suggested a small `fava-sign` crate
  that is told a signature is needed and signals when it is ready or rejected; the same morning the
  user relayed a critique that fava-accounts already signs, an agent proposed putting waiting for a
  signature in fava-accounts instead, with no `fava-sign` crate, and the user said "update the spec". The
  later held until 2026-10-28, when waiting for a signature moved into the signer (see fava-signer); there is no `fava-sign` crate.
- Signer encryption and NIP-46 support "are not to be done yet" (2026-09-24). Changed for
  encryption on 2026-11-02 (below); NIP-46 stays not to be done yet.
- An agent called `Fava::log_in` a second door beside fava-accounts, and the user asked for it to be
  removed (2026-09-24, see fava).
- Our own signer's own produced signature is not to be checked by anything downstream of the signer:
  "no, our own signer's signature shouldn't be checked! you keep trying to add WAY more pre-emptive
  checks across boundaries that needed! you should ALWAYS default to LESS checks, err on the side of
  NOT checking things rather than on pre-emptive checking/validating things" (2026-10-10 09:31 UTC,
  Pi session `01a11608-2203-76b7-adb6-4872f2b835b2`). Sharpens the "err on the side of deleting
  checks" direction (2026-10-01, see Publications) and "always err on the side of validating LESS
  than OVER-validating" (2026-08-26, see Protocols) specifically against our own signer's own
  produced output (see fava-events and fava-publications for where such a check would otherwise sit).
- Signers belong to scopes, not to a registry (2026-10-28, Pablo), changing the earlier design of
  known accounts, a current account, signer attachment, availability and a wait for an attached
  signer. On a review of that design the user said: "I would say most of those responsibilities are
  YAGNI; I'm not sure if there's a point of having a "fava-accounts" concept at all"; "a signer can be
  created (could be a local (always available) signer, or a remote (might not be available right
  now) signer), regardless, the signer object is always available, even if actual operations from the
  signer are not immediately available"; "fava can be told "use this signer by default""; "scopes
  are told "use this signer", so there's no "lookup" and "waits if that signer is missing or
  unavailable" only makes sense for when a signer is a remote signer that can't sign, but the remote
  signer CAN receive a .sign() order, but it can't fulfill it until the remote signer comes online,
  but that's something the remote signer should own anyway"; "we would expect publications that have
  a signer need on a signer that is not available to just sit there with a "signer for x
  unavailable" type of error or something"; "Don't we always know the public key that we want to
  publish something with?"; "I do care about republications of other people's events." This changes
  the 2026-10-14 choice to keep "account" only in that no registry of accounts exists. The earlier
  entries on how the signer is chosen (2026-07-28 to 2026-10-27) are superseded where they name the
  current account, a lookup of the signer by account, or a wait for an attached signer; the
  rulings on not checking our own signer's output, one signing operation and private-key encoding
  stand.
- Read-only scopes (2026-11-02): "I want to add read-only support so I can do something like use a
  scope from the point of view of some npub": a scope can name an account without a signer.
  Related wish, 2026-07-23 ([wanted capabilities](notes/wanted-capabilities.md)): "read only
  sessions … $currentPubkey changes".
- Direct signing may derive a fresh event from an existing one (2026-10-28 12:14 UTC, Codex
  session `01a181ef-db13-7233-8deb-49cbf0a40588`). An agent explained that converting an event
  through `EventBuilder::from(&event)` clears its `pubkey`, `created_at`, `id` and `sig` before
  finalization fills them again; the user answered:

  > that's fine signer.sign(event) can wipe those fields

- Signer construction and direct signing input (2026-10-28, Codex session
  `01a181ef-db13-7233-8deb-49cbf0a40588`; exact earlier UTC times unavailable). The user asked, in
  this order:

  > can we do LocalSigner::from(nip19::decode(<nsec>)) so that it also works with LocalSigner::from(nip49::decrypt(<ncryptsec>, <password>)) ?

  > should we make accounts.sign be able to take a non-finalized event builder so that it calls finalize internally?

  > what if we also make the signer itself accept a fava-event-builder

- Signer encryption (2026-11-02 08:36 UTC, Claude Code session
  `7d04c8c2-9847-46b1-ab8c-cb7172c43e75`):

  > we need to add nip04/nip44 encryption/decryption support to signers

  This changes the 2026-09-24 "signer encryption … not to be done yet"; NIP-46 support is still
  not to be done.

## Authentication

- NIP-42 is something the app gets called by when a relay says it needs authentication, not
  something a write intent says; AUTH is triggered by the relay, not by a publication (2026-08-17);
  authentication happens where the relay asks for it, through the app's policy, and the publishing
  code does not determine it (2026-09-03). It is not only for publishing: reads and writes both meet
  it (2026-08-30).
- There is no "public" access. A connection is unauthenticated or authenticated; "it's either auth
  or not auth" (2026-08-17). The unauthenticated state is called "Unauthenticated", "NOT … PUBLIC"
  (2026-09-01). In between, an agent proposed relay identities `RelayAccess::Public` and
  `RelayAccess::Authenticated(alice)`, keeping public and Alice-authenticated use of one URL
  distinct, and the user agreed (2026-08-24); the distinction holds, the name does not.
- An agent's finding that NIP-42 visibility is connection-scoped: the user agreed (2026-08-17,
  earlier repository); what it covered is not recorded.
- One policy, at the engine level ("at the fava engine level"), answers for reads and writes, and
  the app decides when to say yes; a policy at the query level would mean a separate one for
  publishing (2026-08-30). There is only one authentication mechanism against a relay, so there is
  nothing to split (2026-08-30).
- The app must be able to ask its user, per relay and per case, whether to authenticate
  (2026-08-11), show a dialog, and act on the answer: no AUTH happens until the user answers, and
  the moment the user answers it authenticates and the publish goes out, "all as effects/signals"
  (2026-08-30). The user asked whether rendering the prompt is what the auth policy should do, a
  callback the app registers, "isn't that what we had decided?" (2026-09-01).
- An agent proposed a `Defer` decision, a signal for pending authentication demands, and holding the
  waiting publication; the user agreed ("Yes, fold it in.", 2026-08-30).
- The app should be able to decide whether to authenticate to a relay, without fava mandating a
  closure (2026-09-03).
- The user can accept, reject or ignore. Accepting authenticates and what was pending continues;
  rejecting finalizes what was pending; ignoring leaves it pending with nothing happening
  (2026-08-31, directional). The app policy runs even when the app has no signers, since the app may
  let the user sign in then (2026-08-31).
- Fava should always listen for auth challenges and apply the app's policy (2026-08-31).
- An agent restated what the user wanted from authentication in eleven points and the user agreed
  ("yes, and also …", 2026-08-31): fava handles the proof itself, once per connection, for reading
  and writing; proving identity is a disclosure, so it never happens automatically and the app
  decides per relay every time; the app can hand the decision to the person, and nothing is signed
  until they answer; it works when nobody is signed in, the app offering a sign-in and the new
  account answering; a message being sent does not fail while the prompt is open and goes out once
  approved; after approval the query that got nothing resumes and delivers; the app can see which
  relays are currently asking and answer any of them; the app can tell apart not asked yet,
  declined, rejected by the relay, and accepted but still refused; one account being refused does
  not disturb another's reading or writing on the same relay; one way says "do this as this account"
  for reading and publishing; reconnecting, switching accounts and relays that ask endlessly are
  handled without leaking identity or spinning. Two parts changed later: "accepted but still
  refused" is "just rejected with a different reason" (2026-09-01), and fava should ship policies
  that authenticate automatically (2026-09-03).
- Idea, not settled: an app-facing relay status such as "connected, authed, reconnecting"
  (2026-07-13).
- What triggers the policy: the relay sending `AUTH` at any point, or an `OK` or `CLOSED` with
  `auth-required:` (2026-08-31, directional).
- Publishing: if the relay asks for auth to publish, the app's logic runs; if the app decides not to
  authenticate, that publishing responsibility "is terminated with the auth failure" (2026-08-19).
  An agent asked whether `auth-required:` makes the relay's delivery rejected; the user: rejected
  "when the app policy says not to auth to the relay" (2026-09-01). The publish on that relay does
  not advance until there is a decision; there is no giving up without one (2026-09-01).
- An observation that meets "you need to auth" receives data once the app chooses to authenticate,
  without the app doing anything (2026-08-31, 2026-09-01).
- Signals and state machines: a connection moves from authentication requested to rejected or
  accepted by the policy, then authenticating, then failed or authenticated as the account; what
  waited carries on, or fails because authentication was required and did not happen (2026-09-01).
  The relay connection's state changing is what makes waiting REQs and EVENTs carry on; the
  authentication code does not know about them (2026-09-01).
- Reads and writes need not know about authentication; they need to know that authentication stopped
  them, and may wait for the relay's authentication state the way they wait for it to connect. An
  agent proposed that the authentication owner expose no connection state; the user agreed
  (2026-09-01). Earlier, on 2026-08-31, the user had written that reads and writes "CAN see
  auth-required as a status", independent of what triggers authentication. Which of the two holds is
  not settled by the user's words.
- AUTH is written into the existing relay connection, never a new one opened for authentication
  (2026-09-01). The user first picked an agent's option in which the authentication owner held its
  own lease on each authenticated relay session (2026-08-30); on 2026-09-01 the user said the
  authenticator should not connect to any relay.
- Answering AUTH is sending an event into the relay; it needs nothing separate (2026-09-02). Nothing
  guards against sending AUTH to the wrong relay or connection: "this should simply not have any
  protection whatsoever" (2026-09-02).
- A relay that accepts the AUTH and still answers "restricted:" has "just rejected with a different
  reason" (2026-09-01). "Authentication denied" is an authentication status, not a publishing
  outcome or state (2026-09-01).
- Authentication is told when a new connection comes in (2026-08-31); the word "generation" and a
  reset connection as a first-class fact are in Relays (see Relays).
- Who authenticates, in order: for reads, the current account, with an optional signer on the
  request (2026-08-17); then default to the current account, overridable per call (2026-08-30); then
  "let the app auth policy determine what pubkey is used to authenticate" (2026-09-01); then the
  scope's account is used only in case a relay demands auth, with no `req_as`, and when a REQ meets
  an authentication requirement the policy is enacted with the scope's account as the one it
  receives (2026-09-11). This last one holds now for a read whose scope names an account. Whether a
  read that names no account uses the current logged-in account, as the user said of `with_account`
  ("Not specifying it means it uses the current logged in account", 2026-09-03), is not settled by
  the user's later words. A publish authenticates as the account it publishes as, which is already
  known (2026-08-17).
- Connections and accounts, in order: the user floated associating each connection with the
  logged-in account, unauthenticated connections belonging to whoever logs in (2026-08-31, idea);
  then a publish as Bob finds a connection authenticated as Bob or an unauthenticated one, and a
  connection authenticated as Alice does not match, so a new connection is made (2026-09-01); a
  publish as the logged-in Alice uses a connection authenticated as Alice or an unauthenticated one,
  and one as Bob uses Bob's or an unauthenticated one (2026-09-03; a high-level description to be
  checked against the code, not followed literally). The 2026-09-01 and 2026-09-03 statements change
  the 2026-08-31 idea and hold now: a publish as Bob never uses a connection authenticated as Alice.
- `req_as`, in order: an agent planned `req_as(account, ..)` on a relay, giving that account its own
  connection, authenticating as it, with REQs shared only between the same account; the user
  rejected it: "No req_as. The use of the account is just in case a relay demands auth so we may
  auth with that account" (2026-09-11). On 2026-09-18 an agent asked whether to keep separate read
  connections per relay URL and required account, and the user answered "yes". The later answer
  held for reads until 2026-11-02, when the user reversed it (see «One connection per relay URL»
  below): reads under different accounts share one connection. The user did not ask for a `req_as`
  method again; the account is named through the scope.
- One connection per relay URL, changed 2026-11-02. Told that five read-only accounts would open
  five connections per relay, the user asked: "wouldn't 5 read-only accounts use the same relay
  connection if they are all unauthenticated?". He then said of per-account connections: "I
  think this is wrong; I think it should be unattributed until someone logs in on that connection"
  (2026-11-02). His example:

  > socket1= app connects to relay1.com
  > account alice, sub1= subscribe on relay1 with kinds:[1]
  > account bob, sub2= subscribe on relay1 with kinds:[2]
  > both subs continue running, both are on relay (relay1, unauthed)
  > account bob, pub1= publish on relay1 -> relay1 rejects it saying it needs to authenticate to publish
  > account bob, authenticates -> something in fava checks if socket1 can be authenticated -> is there non-bob activity in this socket right now? since yes (because of alice's sub1) -> socket2= new socket2 is opened ot relay1, authenticated, marked as (relay1, bob).
  > account bob, pub2= publish on relay1 -> automatically goes to (relay1, bob) instead of (relay1, unauthed)
  > account bob, sub3 = subscribe on relay1 with kinds:[3] -> automatically goes to (relay1, bob)
  >
  > we end up with sub1, sub2 running on socket1 and pub2 and sub3 on socket2
  >
  > the other possibility would be to authenticate socket1, alice's sub1 remains running but if alice tries to start any new activity on relay1 she would not find any relay with (relay1, alice) nor (relay1, unauthed) so it would create a new (relay, unauthed) connection.

  An agent asked whether this reverses the 2026-09-18 "yes" to separate read connections per
  `(relay URL, required account)`; the user answered "yes". Asked which of the two possibilities
  to follow, the user answered "option 2; simpler wins": authenticate the existing socket, and
  its other accounts' REQs keep running. Asked whether work with no account counts as activity
  of another account, he answered: "if the default scope has bob's account then it all runs under
  bob's account, so it'd prefer (relay, bob) over (relay, unauth) -- if there's no (relay, bob) but
  there is a (relay, unauth) it uses (relay, unauth) -- it remains as (relay, unauth) until an
  authentication is needed". Asked what triggers the authentication, a login or a relay challenge,
  he answered: "whatever is simpler; the idea is that it remains as (relay, unauth) until the
  socket becomes authenticated (not before)". This changes the 2026-09-18 "yes" (reads under
  different accounts no longer use separate connections) and the 2026-09-01 and 2026-09-03 sends
  rule only in how a connection is chosen: work as an account uses that account's connection if
  one exists, otherwise the unattributed one.
- A write under an account must reach a connection authenticated as that account: the user demanded
  that a hard-coded unauthenticated access for writes be fixed, and agreed to an agent's fix that a
  write keeps the relay access it authenticates under rather than its author (2026-08-30).
- Alice's REQs on a connection that becomes authenticated as Bob: a corner case the user does not
  care how it resolves, and it should not delay anything (2026-08-31, 2026-09-01).
- Idea, not settled, deferred as "very very narrow and can be delayed": publishing as Bob through
  Alice's authenticated connection (2026-08-31).
- Results, in order: an agent proposed that a query keep how it accesses a relay and never merge
  results from a public and an authenticated connection; the user approved (2026-08-24). On
  2026-09-11 an agent listed that events read over AUTH as one account (for example a private group)
  are visible to the other accounts' scopes, since every account in one fava belongs to one local
  user; the user answered "9. Yes". Only the merging part changed: results read over AUTH as one
  account are visible to every account's scopes. Separate network work per account for reads held
  from 2026-09-18 until 2026-11-02 (see «`req_as`, in order…»); it no longer holds.
- Fava should provide policy primitives, such as authenticating to relays in the app user's relay
  list and never to relays the app user's follows blocked (2026-09-03); the app user's relays are
  whatever is in that user's NIP-65 list, and what counts is up to the policy (2026-09-07). Policies
  are constructable, so fava can ship normal ones, and run one by one: the first decision is the
  result, and an explicit fallback can end the chain (2026-09-07). The user had first floated an app
  auto-authenticating to relays its user declared instead of asking (2026-08-12); the 2026-09-03 and
  2026-09-07 statements make it a policy fava ships.
- No artificial limit on how many accounts authenticate to one relay: "Rather under validate than
  over validate. Always" (2026-09-02).
- The Mosaico MVP listed no NIP-42 support; that MVP was removed (see Product).
- An authentication document should say how authentication works, what triggers it, and how it
  triggers whatever was waiting on a relay (2026-09-03).
- No authentication enum defined in the query crate, and never two enums for the same thing; one
  source of truth for one fact (2026-08-30).
- The signal that authentication changed is per relay, not one for all relays (2026-09-01).
- The transport says "this connection just requested auth" (2026-09-01).
- Idea, not settled: a "Cancelled" state with a reason such as "authentication user rejected" or
  "relay restricted" instead of "GaveUp" (2026-09-04).
- A write refused with auth-required is sent again once the relay is authenticated by the event's
  pubkey (2026-09-10, a coarse example, "not to be taken literally").
- Authenticating is not a state of a REQ (2026-09-10).
- A subscription scoped to Bob authenticates as Bob if one of its relays requires auth (2026-09-17).
- No signer prop-drilling for NIP-42 AUTH (2026-12-06): answering an agent's analysis of ephemeral
  signer retention, the user rejected passing signers through operations for NIP-42 AUTH — "like I
  think how ndk and rust-nostr do it would make more sense; a signature is gotten, then, once we
  have the signature we shouldn't need the signer at all anymore; if there's a need to nip42 auth
  to the relay that would be a concern of the codepath that deals with nip42" and "propdrilling the
  signer for the auth is fucking insane! the auth policy should take care of that!!!" — and
  approved removing signer prop-drilling workspace-wide ("option A sounds directionally correct. --
  I'm assuming this should simplify things / reduce LOC?" and "ok, let's go this simplified route --
  this does mean that an app cannot show why an event hasn't been published yet (i.e. waiting on
  relay to connect, waiting on authentication, etc) -- but that's an ok trade off until we need it
  if it simplifies things"). Operations pass only the acting account; the auth policy owns
  obtaining the signer.

## fava-relay and fava-relay-pools

- Entries dated before 2026-09-03 were said in the fava and NMP sessions, the earlier libraries
  fava2 replaced; the user treats the three as one product.
- NIP-11: the user asked whether NMP had a reactive way to read relay documents from many consumers
  without firing "a bunch of relay nip11 queries all the time", by caching and aggregating
  (2026-07-13), and said "nip11 is a single http call; not a stream" (2026-07-13). NIP-11 belongs to
  the individual relay, not to a pool or a query crate: "why fava.relay_document(relay) and not just
  relay.nip11()" (2026-09-10), "its obviously something about an individual relay, not a relaypool"
  (2026-09-15). Idea, not settled: use a relay's supported NIPs for decisions (2026-07-13).
- The user wants a relay handle, a relay struct, and objected when none existed: "so we don't even
  have a relay thing? a relay struct" (2026-09-10).
- Relay connections follow demand. The user asked whether a relay would reconnect "even if nothing
  else in the app is demanding connecting to this relay" (2026-08-11). A module says it wants to
  publish or REQ on a relay; that is a demand for a connection, the work happens once connected, and
  the demand goes when the work is done or abandoned; "It's up to the relay pool code to decide 'we
  need to connect', 'we need to disconnect'" (2026-09-09, "not to be taken literally"). "the moment
  a demand for a relay comes, completely irrespective of its a REQ or whatever, the connection
  process begins" (2026-09-09). A simple observe creating its relay connection synchronously and
  blocking the app while the relay is offline was a problem (2026-08-24). The user asked whether the
  connection subsystem "signals the availability of the relay whenever its connected" (2026-09-09).
  Anything should be able to know "the connection to this relay was reseted" as a first class
  citizen (2026-08-31).
- Crates, in order: the user expected a relay's networking and its query execution to be distinct
  concerns, as in NDK (2026-08-19); asked to decouple fava-relay (connection, subscription tracking)
  from fava-relay-pools "where demands/queries for relay connections can be placed" (2026-09-09);
  said fava-relay-pools should receive the demands for connectivity and objected when it was not
  split out (2026-09-10); rejected deleting fava-relay-pools, "relay pool should be a separate
  concern", and said "fava-relay::RelayPool shouldn't exist" (2026-09-15); and agreed with a plan in
  which "each relay (fava-relay) is in charge of managing its demands" (2026-09-15). The user asked
  whether the code executing a REQ should live in fava-relays (2026-09-10). The user wondered
  whether fava-relays had too many responsibilities (2026-09-06).
- Reconnecting: the user expected a relay's retry to be global, not one per waiting event
  (2026-08-15). The user asked for designs "to prevent trying to reach a relay forever that's is
  permanently offline" (2026-08-15). Reconnecting to a relay should resume the publishing and REQs
  waiting for it (2026-08-15). Giving up on a relay that keeps failing, not hammering relays when
  the app reopens, and no visibility into backoff are in fava-publications.
- REQ sharing happens at the relay level (2026-08-17, 2026-09-09, 2026-09-14), without hashing
  filters (2026-08-17). The user first put it as checking whether a filter "that is = or a superset"
  of the new one already exists or is scheduled (2026-08-17), and asked that this be written down
  (2026-08-17, 2026-09-03). Reusing a completed query is in fava-routing.
- Before sending: REQs arriving during a short debounce and compatible with each other execute as
  one, even though they are independent to the app (2026-08-31, 2026-09-09, 2026-09-14); a pending
  `a,b` plus `a,b,c` executes as `a,b,c` (2026-09-14). An agent asked whether a later arrival
  restarts the debounce window; the user answered "original deadline" (2026-09-09). When the
  connection is ready at the deadline, the REQ is sent at once (2026-09-09). The debounce length is
  not the user's: "a few millisecond debounce" (2026-09-14); "I think the debounce is one frame,
  16ms?" was a question (2026-08-31).
- On 2026-12-01, answering an agent proposal to absorb `{kinds:[1], authors:[a]}` into a
  subsequently arriving `{kinds:[1]}` during the debounce window, the user rejected merging them
  (narrowing the 2026-08-17 `"= or a superset"` wording above):

  > "Absorb strictly contained unwritten pending REQs during the 5 ms debounce window so {kinds:[1], authors:[a]} followed by {kinds:[1]} sends one REQ instead of two (no live-REQ regrouping)."
  >
  > that's incorrect; those two REQs shouldn't merge into one. (otherwise the one that asked for kinds:1 of author a will potentially get less events than it expected
- On 2026-11-09, Codex session `01a1bfe2-05e1-7f43-96de-4f4dfe7d6518`, the user requested
  crate-level BDD for request sharing:

  > so what I want to have is intra-crate bdd tests that test this behavior:
  >
  > * when a subscription is sent to relay1 with something like kinds:[1], authors:[alice] and 1ms later, to the same relay it gets kinds:[1], authors:[bob] -- it should aggregate as one subscription with kinds:[1],authors:[alice,bob]
  > * when the alice part of the subscription is alice_sub.close() the subscription for authors:[alice,bob] remains active on the relay, new events from alice make it through to the subscriber even though it called .close(), once the bob observer bob_sub.close() the [alice,bob] subscription is closed on the relay for real.
  > * when the filter includes a limit is not grouped, i.e. kimds:[1], authors:[alice], limit:10 and kinds:[1],authors:[bob], limit:10 doesn't merge into one subscription, i.e. a subscription that inclues `limit`

  When an agent placed the second story under `fava`, the user corrected the placement:

  > why n ot a bdd test on fava-relay? isn't all this behaviors of fava-relay? I don't want fava crate to absorb all behaviors that should exist in their specific crates

  Quoting the agent's claim that this could not prove continued delivery to Alice's
  `fava::Subscription`, the user narrowed the scenario:

  > then just don't test that part

  This excludes that observation-delivery assertion from the requested scenarios. The agent then
  showed three `fava-relay` scenarios: requests queued 1 ms apart within a 5 ms debounce produce one
  Alice/Bob REQ; releasing Alice preserves the shared request without CLOSE or replacement, and
  releasing Bob closes it; distinct-author `limit:10` filters produce separate REQs. The user
  approved those scenarios:

  > sounds good to me

  The agent explained that release means dropping the `fava-relay` request handle; the scenarios
  add no `.close()` API. The user then authorized implementation: "implement".
- The debounce length is settable (2026-11-04). The user asked:

  > I want to make it possible to change the configuration of how to merge subscriptions, right
  > now it uses 5ms; I want it to be possible to change that to any value so that I can experiment
  > with it on the repl manually (like changing it to any large number so I can play with it)

  and, when an agent was building a runtime setter, corrected it:

  > this setting could just be provided at fava builder or something; I don't need to change it
  > beyond setup!() use -- whatever is simplest; I don't need anything complex -- KISS

  So the value is chosen at setup and stays; no setter changes it afterwards. Recorded as relays
  A62 and fava A46. On 2026-11-04 the user then asked for the routers at construction (see fava,
  "Construction does all the setup"); where this setting is made now is fava A49.
- After sending: a REQ that has executed is never merged, narrowed or replaced: "Once a subscription
  fucking executed IT IS NOT DUCKING REPLACED" (2026-09-14), no "post-EOSE" merge (2026-09-14; what he meant, 2026-11-04, is below), and
  the user never asked for "regroup" and "wouldn't mind completely dropping" it (2026-08-31). An
  agent proposed that the relay session mint subscription ids and the regroup machinery be deleted;
  the user agreed ("yes", 2026-08-31). A new REQ is compared with the compatible subscriptions
  already open on the relay: `b,c` against an open `a,b` sends `[c]` and adds a reference to the
  `a,b` subscription (2026-09-14). A new REQ contained in one already executing (`alice` against an
  open `alice,carol`) does not execute; it adds a reference, and the current state comes from the
  cache (2026-09-09). A subscription closes when its last taker leaves (2026-09-09). A fallback REQ
  is not closed when a better route appears (see fava-routing). Promising that the number of open REQs
  "SHALL NOT grow" is absurd (2026-09-14).
- Changed (2026-11-04), answering that at a relay's REQ cap each follow added leaves one more small
  REQ open. The user first proposed two ways to fold the backfill into the open REQ, both by
  replacing a REQ under the same id, which would have changed "a subscription is never replaced"
  above. After an agent proposed a third option and told him a same-id replacement can lose
  events on one relay, he chose the last variant below: close the backfill REQ, create a new
  subscription with the full filter, and close the original one when the new one EOSEs. The
  first proposal:

  > can't we backfill with the new REQ, once it EOSE's we replace it with a full REQ (replace =
  > same ID) but including the full original filter with a limit of 0 (the super small race
  > condition where we might miss an event from the new followed pubkey is acceptable) and once
  > that subscription EOSEs we close the original?
  >
  > i.e.
  >
  > liveIds = < a live set of ids Im interested in >, starts with [ a, b, c ]
  > sub = fava.subscribe({kinds:[1], "#e": liveIds})
  > runs as: REQ id1 { kinds:[1], "#e": [a, b, c] }
  >
  > liveIds gets added "d"
  >
  > runs as: REQ id2 { kinds:[1], "#e": [d] }
  >
  > sends us a bunch of events, and then EOSE.
  >
  > on EOSE we send
  >
  > REQ id2 { kinds:[1], "#e": [a, b, c, d], limit: 0 } // id2 = we repeat the same ID which causes
  > the replacement of the subscription id2
  > once we receive EOSE (which would be immediate since we ask to receive 0 stored events), we
  > close id1.
  >
  > or perhaps even simpler would be to, once "d" is added to the filter we can:
  >
  > 1. replace REQ id1 { kinds:[1], "#e":[a,b,c,d], limit: 0 } (i.e. we add "d" to the filter)
  > 2. start id2 with kinds:[1] "#e":[d] to backfill it
  > 3. once id2 EOSEs we close it
  >
  > the fact that we executed on the relay adding a `limit` shouldn't be factored in when finding
  > subscriptions we can group on, otherwise after adding "d", if we add "e" to the "#e" filter we
  > could evaluate that subscription's filter as not possible to group with (because { kinds:[1],
  > authors:[a], limit: 0 } and { kinds:[1], authors:[b] } cannot be merged together)
  >
  > I'm using "#e" in the example instead of "authors" to make sure that the functionality is not
  > encoded in anything related to "follow" since the issue is not about follows or `author` filter
  > specifically; it's about adding any new item to an array

  Then, on the agent's third option, additions in a second REQ with the first left as it was:

  > so you are proposing a third option where additions go to a second req, so the first req is
  > whatever was in the initial filter; and the second one has whatever is added to the filter;
  > compare that to the backfill where a req for "d" is added and closed the moment that sub2
  > EOSEs and the original filter is replaced with the full list and the limit:0 -- what was the
  > problem you encounter with that aproach?

  And, after being told that the same-id replacement can lose events for existing items on
  khatru:

  > ok, then we can just close sub2; create a new subscription with the full filter
  > ([a,b,c,d]) with limit:0 -- when it eoses, then we close sub1?

  That last message is the variant that holds now. Then he asked about its cost:

  > wait, why does adding one follow still re-downloads all the data we already had??

  He was told the 201 KB is the outgoing REQ carrying all 1001 pubkeys (`limit: 1` returns at most
  one stored event), and that avoiding it means a second REQ for additions. He replied:

  > ok, that's fine

  Clarified (2026-11-04), what his 2026-09-14 "I don't want post-EOSE fucking merge" meant. He was
  asked: "on 2026-09-14 you said 'I don't want post-EOSE fucking merge', and the fold is exactly
  that. Two REQs that both have their EOSE become one new REQ. Does your fold choice supersede
  that ruling when a list grows while a subscription is open?" He answered:

  > By that I meant that:
  >
  > sub1: on relay1 kinds:[1], "#e": [1]
  > sub2: on relay1 kinds:[1], "#e": [2]
  > 5ms elapse since sub1 was started -> gets merged and executes on relay1 as kinds:[1], "#e":[1,2] (subscription id "a")
  >
  > sub3: on relay1 kinds:[1], "#e": [3]
  >
  > what I said is that subscription on relay1 with "#e":[1,2] should NOT merge with "#e":[3]; once sub1 and sub2's where grouped in a single REQ, we don't try to merge them with sub3's demand.

  Then (2026-11-04), on a fold writing the `Req`'s whole filter, values another `Req`'s REQ also
  carries included. He was given: sub1 `[1,2]` writes REQ X; sub2 `[2,3]` shares X for 2 and
  writes REQ Y `[3]`; sub2 grows to `[2,3,4]` and folds into W `[2,3,4]`; a new event tagging 2
  then arrives on X and on W and is merged on arrival. The alternative, subtracting what shared
  REQs cover, avoids the duplicate but leaves sub2 on X with sub1's leftovers and needs a second
  full fold later. He answered:

  > yeah, that's fine; it's such a corner case that it doesn't make sense to try to work around it at the cost of extra machinery and performance...

  Then (2026-11-04), asked three multiple-choice questions on the fold, he picked:
  - The new REQ uses `limit:1`, not his `limit:0` (nostr-rs-relay 0.8.12 never answers an
    all-`limit:0` REQ with `EOSE`): "Keep limit:1".
  - The backfill REQ stays open until the new REQ's `EOSE`, then both old REQs close (khatru may
    run a `CLOSE` before an earlier `REQ`): "Keep: close both on EOSE".
  - Fold after every addition, not only near a relay's subscription cap: "Every addition".

  Then (2026-11-04 22:17Z), asked whether master's split (the primitive `fava.subscribe(filter).flat_map(f)`
  in fava, `fava-follows` a thin DSL on it) is the architecture he wanted: "Yes, close it". Asked
  whether to build handling for a relay's subscription cap now: "Not now".
- An agent described two unsent REQs of different shapes going out as one REQ with two filters; the
  user said "no that's wrong" without saying which part (2026-09-03).
- Subscription ids: with "no strong preference either way", the user thought the one that knows all
  current ids is better placed to choose them (2026-08-31). An agent proposed plain `fava-<counter>`
  ids with no label; the user agreed (2026-08-31). An agent found that refusing to open a session
  against a relay declaring a shorter maximum subscription id could not be built and proposed an id
  width within NIP-01's 64; the user agreed (2026-08-31).
- A second in-flight send of the same event to the same relay "shouldn't be rejected at all"
  (2026-08-31, answering an agent's question whether refusing it was a guard or a rule).
- What a REQ gives, in order: in an earlier repository the user asked whether whatever opened a
  relay subscription should receive that subscription's events (2026-08-31). On 2026-09-10 the user
  said `relay.req()` does not wait for anything and "just needs to stream whatever fucking thing the
  relay sends back, like the fucking events, or signal when the fucking thing eoses". On 2026-09-14
  the user changed this: "there should be NO readers of relay.req()", "THERE ARE NO DIRECT
  CONSUMERS", and a REQ "should send whatever fucking came in the wire so that fava-events processes
  it". fava-relay must not fan events out, does not store what the relay sends, and must not
  re-relay events from fava-events; "a store is required" (2026-09-14, see fava-event-store). The later
  statement holds.
- A REQ's state: the relay is connected or not; a REQ on a relay that is not connected is pending
  and is sent when the relay connects; there is no connecting or writing state for a REQ; a relay's
  closing of a REQ matters (2026-09-10). Whether EOSE is a state or a flag is not settled (see
  fava-subscriptions).
- fava-relay does not verify event signatures: "MUST NOT check signatuer itself" (2026-09-14). The
  user asked why fava-relays would need to query the store (2026-09-14). It hands the event to
  fava-events directly, which sends it to the store; the call could be `Events::accept(event,
  source)` (2026-09-15). A relay's message is not JSON-decoded twice (2026-09-15).
- Frames: a relay's message is decoded in a single place and routed to what it answers (2026-08-31);
  keeping the transport ignorant of NIP-01 is pointless because "nip01 IS nostr, and it is
  MANDATORY" (2026-08-31). Callers do not build envelopes; they call verbs like
  `relaySession.event(...)` and `relaySession.req(...)` (2026-08-31). An agent asked how much of a
  transport rework to do; the user chose typed frames plus routing each frame to its consumer
  (2026-08-31), and then one change in which the session speaks NIP-01 both ways (2026-08-31).
- Verbs, in order: the user asked for "the other nip01 verbs like relay.count, relay.search"
  (2026-09-10). On 2026-09-15 the user had NIP-50 search removed completely, everywhere: "it's too
  early to support that". `count()` was kept at first (2026-09-12) and deleted on 2026-10-22 (see Product).
- Sends: if the EVENT was written and the websocket died, the send fires again when the relay
  reconnects (2026-09-10). What an app sees of a relay's answer, and retrying by publishing again,
  are in fava-publications.
- Which connection serves which account, and answering AUTH on a relay's own connection (see
  Authentication).
- Relays are plain relay URLs; canonicalizing, deduping and refusing empty relay lists belong in the
  lower layer where REQ and EVENT converge, not in every place that takes relays (2026-08-12).
  Separate read and write relay types are in fava-scope.
- Idea, not settled: a gate at connection time that refuses relays on the user's NIP-51 block list,
  enforced where connections are made, not in routing (2026-08-11, "food for thought"). Local
  addresses are not filtered (see fava-routing).
- Idea, not settled: relays exposing their active subscriptions, or a central place scoring relays
  for routers (2026-09-10). Settled the same day: ranking relays, such as favouring connected or
  better-scoring relays, is for the future, "not to do now at all", but the design should not shut
  it off (2026-09-10).
- Names: "generation" for which connection is an obscure, meaningless word: "why call it
  "generation" then if it means connection?", and not using it, "yes I want that done" (2026-08-31);
  the user disliked "RelayReadPhase", "RelayReadEnd", "RelayDocumentState", "Present" (2026-09-10)
  and "RelayReplayState" (2026-09-04). On 2026-08-19 the user called "demand" a terrible name; from
  2026-09-09 the user described relays in terms of demand, without saying whether the objection to
  the name still stands.
- The user asked whether NMP's bounded "worker queue" was "very YAGNI" (2026-08-11), said an
  unbounded inbox is "not a bug" (2026-08-17), and asked why boundedness is needed at all
  (2026-08-26).

An agent proposed removing the NOTICE stream and correcting the transport's handling of unreadable
text. The user rejected removing NOTICE, authorized the transport work, and asked for fuller
explanations of the other three proposals:

> "remove the unused notice stream" means that apps wouldn't be able to see NOTICE that relays send? that shouldn't be done, this is something we need to provide as a feature.
>
> do send a subagent to work on the transport issue.
>
> for the othre three proposed ones give me a more in depth explanation, a few paragraphs and/or code samples would suffice, but a single one-liner is not enough to understand what youre proposing.

2026-10-07, current Codex conversation; exact UTC time and session attribution unavailable.

Making `RelayMap`, the type `FavaRelayPools::relays()` returns, public so apps can name it, after
an explanation proposing a `pub type RelayMap` with a doc comment on the key; 2026-10-28, Claude
Code session `db811207-3f40-4f03-ae87-698c2e5b1d16`; exact UTC message time unavailable:

> ok, I guess it sounds simple enough

Keeping why a relay did not connect: the user asked "do we currently have any way to check what's
the per-relay status of the subscription? ... or if we're still waiting to connect to a relay or
whatever?". An agent offered to keep the last connect error on `Relay` next to `connected()`; the
user answered (2026-10-28, current conversation; exact session and UTC message time unavailable):

> yes, keep the reason it didnt connect I guess

Seeing a relay's EOSE only after the events sent before it: an agent reported that an app can
read a subscription's EOSE as received while events the relay sent ahead of that EOSE have not
reached it yet. The user answered (2026-10-30; exact session and UTC message time unavailable):

> EOSE needs to be seen by apps in the right order, yes

A REQ's conversation reaches the app per relay (2026-11-02, Claude Code session; exact id and UTC
message time unavailable). The user called the oldest `created_at` that `fava-relay` added to a
REQ's progress a hack:

> the fava-relay ReqProgress::oldest_created_at is a hack specific for this particular case

What holds now: it is removed, and a request hears its relay's event frames, `EOSE` and `CLOSED`
(fava-subscriptions, below, has the callbacks). Naming the frame callback:

> don't call it on_frame -- call it on_event_seen() which provides the event id and the relay it was seen on

On a request that joins a REQ already past `EOSE`:

> let's KISS; no special treatment for late joiners; they get EOSE immediately

A callback that blocks is the developer's to fix, in the user's words as relayed by the
coordinating session:

> IF A CALLBACK BLOCKS FOREVER THE DEV SHOULD FUCKING FIX THE CALLBACK

### Raw traffic monitoring

On 2026-11-04, Codex session `01a1a6bd-386e-72e0-8bba-2ddb32827aaa` (exact UTC
message times unavailable), the user asked for runtime traffic monitoring:

> of fundamnetal importance is that what I see on the repl is of the eact ordering as it's happening on the wire, and that nothing comes out of order, or is missing -- what would be the best way of doing this?

> do we have the api to attach an "on_traffic" to a relay after the fact? like once the relay is already connected?

He rejected monitoring work when no monitor is installed:

> so we pay a small penalty for something that would seldom be used; not qcceptable

He specified a callback boundary, with no traffic buffering in the library:

> I dont want either relay, transport or websocket-transport crates to "buffer" the traffic; they should literally just call a callback with "this was sent/received to/from relay x" -- why are you overcomplicating things?

He asked for direct access instead of callback mediation by `fava-relay`:

> can't fava-relay just give me an acessor to get the underlying transport instead of fava-relay mediating things?

After the agent distinguished the shared connection factory from each opened connection and
proposed exposing the connection, the user asked:

> when there's no on_traffic installed then this will have no impact, right?

The agent stated that the normal per-message path must do no monitoring work. The user
authorized implementation:

> go ahead meaning implement

On 2026-11-06, about the REPL's `$connection.on_traffic()` (exact UTC message time unavailable),
the user said:

> what irks me is that there's some hack that calling on_traffic() makes up some bullshit

> I think this should be explicit like $traffic = TrafficWidget::new($relay) or something like that

### WebSocket liveness, dial timeout, and app-triggered wake checks

On 2026-12-03 (current session; exact UTC message time unavailable), reviewing the consumer
incident report in `feedback/websocket-silent-connection.md` and an agent's recommended timings
(`30 s` idle WebSocket `Ping`, `10 s` `Pong` / inbound-activity timeout, `20 s` dial timeout), the
user confirmed the timings and dial timeout and asked for an app-triggered wake/online check:

> I think for timing the recommendation is good
> and for scope it would be worth having this dial timeout
>
> some platforms are able to know "I just woke up" so perhaps we can allow apps to call some kind of forced ping or something like that to check if the connections are working or to attempt right now to reconnect? I dont know, but I imagine if I close my laptop for the night and the next morning I open my laptop, an app could have access to see "the computer just woke up" or "the phone just connected to wifi" and the app could tell fava, "bro! I think we're online but we werent a second ago, check your sockets!"

In the same session, the user confirmed including the app-triggered wake/online check and exposing
`Fava::check_connections(&self)` on `Fava` (Option A, alongside UniFFI `Fava.checkConnections()`,
`FavaRelayPools::check_connections(&self)`, `Relay::check_connection(&self)`, and
`TransportConnection::check_liveness(&self)`).

## fava-event-store

- On 2026-10-23, in the current Codex conversation (exact UTC message time unavailable), an
  agent proposed the SQLite storage phase: parsed event fields and indexed queries, separate
  event–relay associations, additive duplicate writes without rewriting immutable events, and
  baseline/target README/implementation/comparison in that order. The user approved:

  > do it

  This authorizes the previously deferred parsed-storage slice. Concrete schemas and query plans
  remain agent implementation decisions, within the existing cache ownership boundary.

- On 2026-10-17 12:48 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`,
  an agent asked whether this implementation should require an event-cache backend and include
  the configurable in-memory LRU adapter; the user selected "Require backend + LRU (Recommended)".
  This settles the backend and adapter choice. On the same day the user removed the store-read
  bypass: "weather reads may bypass reading from the event store -> we can remove that", while
  requiring a relay query for current data even when it is cached (10:53 UTC, same session).
  Changed on 2026-11-02 for reads: "skip_cache()" (see fava-scope).
- On 2026-10-17 12:43 UTC, the same session, the user assigned received-record visibility to
  the cache: "It's the responsibility of the event cache to provide what it has been given,
  regardless of when/how often it writes to disk". Avoid a second large filter matcher in
  `fava-events`; the cache and unfinished fava-publications answer matching reads. Small cache races
  are acceptable: "simplicity is preferrable". This replaces earlier per-reader cache bypass
  and physical-flush-dependent seeding mechanics; physical storage behavior remains the adapter's.

- On 2026-10-17 the user asked: "Implement the plan in a fresh context. Treat the plan as the
  source of user intent, re-read files as needed, and carry the work through implementation and
  verification." The supplied plan, "Remove separate ephemeral-event handling", keeps ephemeral
  records in ordinary fava-events and fava-subscriptions state and excludes signed and unsigned ephemeral
  writes in the shared store before enqueueing. All submitted retired ids and existing reads remain
  unchanged, including when every record is excluded. Physical adapters stay unchanged.

- The event cache is its own area, with efficient indexing so it can serve a REQ such as `"#t":
  ['nostr']` (2026-09-03).
- How stores are given to fava when it is built, and the crate folders grouped by purpose, are in
  fava (see fava).
- Which engine, in order: the user asked to start the event cache with "a database
  adapter that's more flexible, like either a nosql or sqlite" (2026-09-04). An agent then offered
  keeping fava-events volatile behind an adapter or making them persistent with SQLite now; the user
  chose volatile behind an adapter, deferring SQLite (2026-09-04). On 2026-09-11 the user asked for
  a SQLite store competing with the first store, so the store is not coupled to one implementation. On
  2026-09-14 the user had the other stores deleted: "sqlite only for now, once things
  prove to work we'll reintroduce other store engines". It is called the "SQLite event cache store",
  never "the only engine" (2026-09-15). On 2026-10-09 the user suggested an in-memory adapter:

  > it might be useful to have a events cache adapter that's in memory just for testing stuff mostly? with like keeping events in a configurable LRU? thoughts?

  The user then limited its scope:

  > no, it only has an LRU, stop expanding the fucking scope! KISSS!

  2026-10-09, current Codex conversation; exact UTC time and session attribution unavailable.
  The later direction replaces the earlier temporary SQLite-only restriction for this proposed
  adapter. On 2026-10-14 the user requested a proposal; implementation remains separate.
- Whether a store is required, in order: the user first said that not providing a storage adapter
  for events "means no events can be stored" (2026-09-04). On 2026-09-14 the user removed the path
  for consumers without a store, a relay-side delivery: it "MUST be removed -- a store is required".
  That holds now.
- The latest SQLite (2026-09-11).
- The store and the ingester are separate things, optimized separately. The store owns storage,
  query running and indexes, and its indexes support every valid NIP-01 filter (ids, single-letter
  tags, authors, since, until): "PROPER SUPPORT at the store level, not a hack" (2026-09-11). Store
  queries honour `limit` (2026-07-12, about NMP).
- Rebuilding the whole database per accepted event is "completely unacceptable" (2026-09-11). Store
  write speed and the realistic cache size are in Verification.
- Watches belong in `fava-events`, never in the store; `fava-events`, not the store, matches and
  delivers events to active subscribers. The store applies expiry itself; no outside caller drives
  it. The ingester is not coupled to the store (2026-09-11).
- An agent proposed replacing the "settled" expiry policy and change log with expiry the store
  applies; the user agreed ("replace whatever policy", 2026-09-11).
- `count` stayed at first (2026-09-11), and the 2026-10-22 deletion of all counting changes this. An agent proposed dropping `count()` because no app used it; the user
  refused: a public API without an app gets an e2e app, "a reason to include it in the right e2e
  app, not to delete it" (2026-09-12).
- Changed by the 2026-10-22 deletion of counting (see Product): the `EventStore` interface required no `count` after it. Earlier, the `EventStore` interface could require `count`, but the count work belonged to each storage
  adapter: "the count() code should be a concern of the individual adapters" (2026-10-10,
  current conversation). This settles ownership of the runtime work, not an adapter algorithm or
  an interface spelling.
- Durability is up to each store; no flush to disk on every commit for SQLite: "It's a cache, if it
  loses things it's completely irrelevant" (2026-09-11).
- Storage failures, in order: after a full disk broke NMP's database, the user first said NMP should
  reopen the store on its own rather than leave it to the app (2026-08-11). On 2026-08-18 and
  2026-08-19 the user rejected all such machinery: loosening write guarantees is "VERY GOOD", any
  persistence error "is completely fine to just lose the data", restoring from the database "is not
  important AT ALL", and "the database is just a fucking cache for the most part.., thats why fault
  tolerance is not important". Offline-first publishing stays important; "faulty disk protection"
  does not. The later statements hold.
- The user answered the earlier question "what happens when cache IO fails?":

  > no errors surface anywhere on queries, observer, etc, nothing like that; only whatever mechanism exists to stats and status of the cache surface errors; but queries and stuff like that just returns empty when there are errors on the event cache
  >
  > KISS

  Current conversation; exact timestamp/session provenance is unavailable. Cache-read failure supplies
  empty cache data. It does not add an error result or error channel to queries or observers; physical
  backend failures remain internal to the cache owner except through its cache stats/status. Changed
  on 2026-12-03 below for storage reads and one-shot queries (`Result`); live `observe`/`subscribe`
  remain infallible.
- An agent answered the user's question about NMP storage: no particular engine or schema is needed,
  but an embedded ACID store with transactions and crash durability is, with atomic, crash-safe
  acceptance; the user agreed ("good answer. Yes.", 2026-08-19). On 2026-09-11 the user made
  durability each store's choice ("if it loses things it's completely irrelevant"); that holds now.
- The disk space the database takes is "so far off from being a priority" (2026-08-17).
- No encryption at rest: the database is on the user's device and "already trusted" (2026-08-12).
- The database has no protocol-specific awareness: it "shouldn't have any nip29 awareness"
  (2026-07-13).
- Stored representation: the user objected to storing events as JSON instead of binary, and to
  re-parsing JSON on the way out, citing nostrdb's optimizations (no-copy buffers, binary encoding,
  32 vs 64 bytes) (2026-07-12, 2026-07-13, 2026-08-17, about NMP). On 2026-09-15 the user asked
  whether fava2's SQLite store keeps events as JSON and ids and pubkeys as strings or bytes. Not
  settled for fava2.
- Canonical event terminology is "replaced" (2026-10-20, current conversation): "The canonical term
  is \"replaced\"". Applies throughout code and documentation.
- Replaced replaceable versions are dropped immediately (2026-08-19, a ruling an agent asked for);
  an agent proposed reading or keeping every stored version of a replaceable event, replaced ones
  included; the user declined ("I dont think we need that", 2026-09-04).
- An agent listed an open ruling on kind:5 deletion for NMP, without restating the question; the
  user answered "Leave up to the apps", then said what the library itself still does when it
  ingests or publishes a kind:5 (next entry) (2026-08-19). What exactly is left to apps is not
  stated.
- A kind:5 deletion by the same author marks the deleted event as deleted, so it is not refetched
  and resurrected later; one author cannot delete another's event (2026-08-19, a ruling an agent
  asked for). Deleting a post marks it deleted in the events database right away (2026-08-18).
- The store rejects an older event on the same coordinate when it saves (2026-09-14). Whether the
  store or `fava-events` applies the Nostr rules, in order: on 2026-09-14 an agent offered a design
  with a store that only queries and saves, the store saved before observers are told, and
  `fava-events` applying the rules under one lock; the user chose it. The same day the user moved
  the rules back into the store ("It obviously belongs to the store implementation to reject an
  older event on same coordinate during the store.put(event)") and rejected any lock ("What lock?
  Why is a lock necessary at all?"). Recording a copy's relay belongs to the store, not
  `fava-events` (2026-09-14). The later statements hold: the store applies the rules, and there is
  no lock in `fava-events`.
- When the store is written, in order: on 2026-09-11 the user said events go to `fava-events`, which
  delivers to matching subscriptions and then gives them to the cache, "fire and forget". On
  2026-09-14 an agent asked whether to keep that or save before notifying, and the user chose the
  design in which the store is saved before observers are told. The later choice holds.
- The store provides `has_event_id`, in order: first "best-effort … no false-negatives, can have
  false-positives" with an LRU in front (2026-09-14 12:50, the user's own proposal, made when an
  agent listed where its design pushed storage work into `fava-events`); minutes later, when the
  answer is unknown "it fucking checks the fucking database for that fucking id" (12:55). The 12:55
  message holds: an unknown id is checked against the database.
- What `save` returns, in order: the user rejected making every store report what a save did or a
  commit number: "DO LESS" (2026-09-14 13:53). An agent then asked whether `save` should return the
  events it kept and removed; the user answered "sure, whatever" (14:22), then asked why it needs to
  return `kept` (15:28), and described a model in which `fava-events` keeps the best known version
  per coordinate in an LRU and asks the store only when it does not know (15:55; see fava-events). The
  later question and the LRU model call the 14:22 agreement into question without withdrawing it in
  words (an agent, not the user, then said `save` returns nothing in that model), so whether `save`
  returns what it kept, or anything, is not settled. Idea, not settled: the store's save could
  signal an attempt to store an already-deleted event.
- Answering an agent's proposal of a `fava-event-store` crate for the store interface, shared rules
  and planner, the user said it "would probably just be a types thing but no implementation/runtime
  right?" (2026-09-11).
- Ephemeral events are never written to the cache (2026-09-11). Cited by the user as the model for
  how the cache decides its own eligibility: a plain rule the cache owns, not a type enforcing it
  (2026-10-10 09:31 UTC, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2`; see Product). The same
  is wanted for any future unsigned-event exclusion.
- The user criticized a `Feed` whose only purpose was for the cache to learn what to store:

  > so fava-events grew an entire "Feed" concept and supporting machinery which only purpose is for
  > the event cache store to read and see what it needs to store? that sounds pretty stupid

  > ok, how do you propose this works then now? did ypu update the pad?

  2026-10-10, current conversation; exact UTC time and session attribution unavailable.
  The second question asks for a proposed replacement and whether the Pad was updated. Neither
  question approves a replacement, delivery channel, or API signature.
- Only `fava-events` hands events to the store; relays neither store what they receive nor query the
  store (see Relays).
- Caches that can should let a subscription start with its results available synchronously, "up to
  the cache" (2026-09-11, answering an agent's question).
- The user thinks the store should use the same scope as `fava-events` and publishing (2026-09-11,
  see fava-scope). In an example scope the user described loading from the cache "only from events that
  we know came from relay 1 or 2" (2026-09-07).
- Schema checks: in the first fava, tests for wrong persisted schemas are "completely pointless
  code", as is the code that rejects them, when there is nothing to migrate (2026-08-30 17:54). Four
  minutes later an agent asked what happens to a store's schema check and its mismatch test, which
  make a stale store refuse to open with a named error; the user chose "Keep it" over "Delete both"
  (2026-08-30 17:58), which changes 17:54 for that check. On 2026-09-06 the user required the
  codebase to be free of "any type of code that allows for ANY type of compatibility with prior
  versions". That goal does not name the check, and a check that refuses an old store allows no
  compatibility, so whether it withdraws the 17:58 answer is not settled.
- On 2026-10-19 the user said:

  > the event cache should never ever ever store ANY ephemeral events, there's no need at all to
  > have any code other nooping when it receives a "save this event to the cache" (i.e. check if
  > it's ephemeral, if it is, skip it)
  >
  > remove the unused time machinery

  2026-10-19, current conversation.

- Cache queries limit, admit relays and drop expired events themselves (2026-10-28, Claude Code
  session; exact UTC times and session identifier unavailable). On the size of an observation's
  backfill, the user said:

  > the backfill should limit at 500 or something like that, and ideally it would be the cache direcetly sending the newest it has so, if the cache supports sorting via an index, we can benefit from that.

  On an explicit limit against a cap:

  > an explicit limit wins over a hard cap

  On who applies the limit:

  > the limit should not be applied by fava-observation, it should be applied by the event cache store instead of by the consumer of it

  On what the cache's answer guarantees:

  > it's ok for the event cache to return less on these cases; doesn't need to be perfect -- it should not send invalid events that don't match because of expiration/wrong relays, but the event cache's query is not a hard guarantee that if you ask for x and you get < x that there are no more events. that said, yes, event cache should not return expired events (the cache could be told when an event has expired fairly simply and just delete it, couldn't it?), and yes, the event cache should be told the relays, but the event cache sqlite adapter shouldn't do an expensive join; it should simply return less events.

  This changes where the 2026-10-21 observation limit is applied (see fava-observations): the limit
  still bounds only the stored backfill, but the cache applies it.

- On 2026-12-03 (current session; exact UTC time unavailable), answering whether `fava-event-store`'s
  fire-and-forget writes work for `fava-relay-server` (or whether relays need synchronous durable
  writes) and whether adding a shutdown `flush()` would help, the user said:

  > the fire and forget is fine; it's a small cornerstore -- there are no guarantees in life. that's fine that the relay answers with OK true meaning I accepted this event... whether its persisted or not.. its fine if its not fully guaranteed. Yes, perhaps adding a flush() would be useful for shutdown though.

- On 2026-12-03 (current session; exact UTC time unavailable), answering whether to keep replaced
  rows in storage for restoring older versions or hard-delete them and drop `EventCache::versions`,
  the user said:

  > let's just delete them -- we can revisit how to make the restoration of older versions work, but that's very much YAGNI compared to all this stuff youre pointing to

  This aligns with the earlier 2026-08-19 and 2026-09-04 rulings to drop replaced versions
  immediately, and changes the 2026-10-16 `fava-events` behavior that kept replaced rows in
  storage: replaced rows are hard-deleted from storage, `EventCache::versions` is dropped, and
  same-session cancellation of an unconfirmed local replaceable edit uses lightweight in-memory
  rollback inside `fava-events`.

- On 2026-12-03 (current session; exact UTC time unavailable), answering whether storage read
  methods and one-shot `query().get()` should return `Result` instead of silently returning empty
  results on error while keeping live `observe`/`subscribe` infallible, the user said:

  > yeah, a reading error can return a result; sounds better for clients too, right?

  This changes the earlier empty-result read-error ruling above: storage read methods and one-shot
  `query().get()` return `Result`, while live `observe`/`subscribe` remain infallible.

- On 2026-12-20 in the current Codex conversation (exact UTC time unavailable), the user selected
  “option A” from the [relay policy batch decision](spiti://note?group=2995f147-4b25-4074-ae03-a32f7ef8a7bb&path=/projects/fava/work/audits/2026-12-20-workspace-and-crates/needs-decision).
  A historical query concurrent with one admitted relay policy write sees the complete state
  before or after its changes. Physical persistence can remain asynchronous, as agreed on
  2026-12-03.

## fava-observations

- On 2026-10-21, Codex session `01a14f98-82bf-78e0-abf7-9700003421cc`, the user corrected observation output:

  > 3. why are the relay-association map cloned? all each observation wants to know is the list of events that are relevant to it; if observation A has a scoped "give me events only from relay A" the relay<>event association including relay A is relevant to the fact that the event needs to be provided to the observation, but the relay where it's seen doesn't need to enter the observation list; if the app wants to show a "this event was seen on relays 1, 2, 3, and 4" a different mechanism should be used for this kind of thing

- On 2026-10-21, in the same Codex session, the user settled observation limits:

  > of course not!!! a limit:20 means "give me up to 20 stored events", but new events after EOSE continue to arrive!!!! FUCKING OF COURSE! the events that the observer is seeded with from events we already had when the observation started should respect that limit that was provided, but, as new events come in, the observe OF COURSE receives them and grows past fucking 20!!!!!

- On 2026-10-22, in Codex session `01a14f98-82bf-78e0-abf7-9700003421cc`
  (exact UTC message times unavailable), the user specified direct observation dispatch:

  > "Newly opened observations or changed filters still need their first evaluation" => yes, we've already covered this with the fact that new observations ask fava-events for a backfill/seeding of what's already there!
  >
  > "Signature changes" => this doesn't change anything in any observation matching; "which observations already have event X? ok, here is the newer version of event id X"
  > "deletion and replacement also need their own handling." => "which observations have event X? it no longer exists, remove it. For replacements this other rule applies: I have this newer version of that coordinate; does this newer version match your filter? yes? then replace it with this event Y. no? then proceed with the deletion from your list"

  The user rejected rebuilding complete observation snapshots:

  > "That copying follows from complete, immutable, flat snapshots after every change" => I never asked for this fucking requirement! Who the fuck said that I wanted that?? Why all this hard stuff? why don't we we just tell the consumer "yo, this new event arrived", "yo, this event id x is deleted, remove it", I don't understand why we need to keep this fucking bullshit list and update it and move it and do all these hard things

  This changes the earlier accepted snapshot delivery plan for observations.

  > "Same body with a newer relay timestamp" => why on fuicking earth would fava-observations CARE about relay timestamp? fava-observerations should not even receive that information; it's something that *might* be useful for the event cache store to keep, and that's even maybe not that useful, but certainly it's not fucking something that the observations need to know/care about

  An agent proposed incremental additions/updates/removals, held-ID routing for signature changes
  and removals, avoiding repeated matching, timestamp-free observation inputs, consumer migration
  and renewed burst measurements. The user approved: "go ahead". On 2026-10-23 the user said the
  event cache may drop relay times too (see fava-publications).

- Observations hold event IDs, not events (2026-10-23, Claude Code session
  `6f7b4939-1cfc-4c6b-9853-a082f046cdee`). At 11:46 UTC, in a forked side conversation (sent
  mid-turn), the user questioned the held list of events:

  > for observations holding events; I thought we had agreed that fava-observations was just going to communicate changes in the items, but that it wasn't going to hold the list of items; I think the only reason we were going to keep the list of events is so that we know to tell the consumer of fava-observations to add/replace/remove an item

  The agent answered that observations still need IDs for dispatch and that the event itself should
  not be held. Later the main-session agent asked whether observations keep the shared `Arc` or a
  bare ID, with the cost that an event the cache evicted and the app dropped cannot be
  author-checked by a later deletion of its ID. At 15:32 UTC the user answered:

  > I think they should keep the event id, but I'm not sure; the "the cache evicted" scenario is a corner case that's not worth it unless we prove it's a problem

  At 12:00 UTC, on observations that mix an `ids` filter with a broad filter (a replaced version
  returned for the `ids` filter can also match the broad one), he had said:

  > yes, this is a vey niche case though, so would be ok to leave either for later; if it adds a lot of machinery for this check we can simply not fix that corner case. Pragmatism.

- Where the backfill limit is applied (2026-10-28): the cache applies it, not fava-observations;
  the ruling is under fava-event-store ("Cache queries limit, admit relays and drop expired events
  themselves"). It changes who applies the limit that the 2026-10-21 correction above settled, not
  what the limit bounds.

### One change per store step

The user first asked that consumers be told per item: "yo, this new event arrived", "yo, this event
id x is deleted, remove it" (2026-10-22, above). A replacement therefore reached consumers as
`Removed(old)` then `AddedOrUpdated(new)`, and a consumer briefly held neither version. On
2026-10-28 the user changed this: a store step's changes reach the consumer together. Asked whether
a replacement should be one change, and the backfill too, the user answered:

> the observation change for a replaced event should set both, AddedOrUpdated(new_event), Removed(old_event_id)

> yes, the backfill is right like that

2026-10-28, Claude Code session; exact UTC time and session identifier unavailable. This changes
the per-item delivery of 2026-10-22 for replacement and for backfill.

### Unknown filter keys: deferred, needed later

Asked whether an app can use a filter key fava does not know, the user asked:

> do we need to explicitly name all filter names explciitly in the repl? like what would happen if I do `$filter = { some_bullshit: "hello" } ?
>
> same question for the actual rust code; can an app use a filter like "{ some_made_up_filter: "...." }" ?

Told that unknown keys are rejected because the cache could not match them, he asked:

> why wouldn't it be able to compare filter1 = { something: [1] } with filter2 = { something: [2] } ?

Told that comparing opaque keys is easy and the obstacle is local matching (a subscription matches
every event from fava-events against its filter, and cannot evaluate an unknown key), he said:

> re: unknown keys in filters: ok, that's fine; jot down as something to revisit in the future because we will need it

2026-11-03, Claude Code session `e36bbda3-6238-472d-bd71-66d4fcfde555`. Unknown keys stay rejected
for now; the capability is wanted later ([Wanted capabilities](notes/wanted-capabilities.md#reactive-queries)).

### Filter types apps see

On 2026-11-03 (12:18 UTC, Claude Code session `8979242c-16f9-46aa-adb1-f6c34aadbb7b`), on seeing
the filter types on `master` (the live `Filter`, the one-instant `FilterSnapshot`, and
`FilterInput` with `FilterInput::live`, which `fava` re-exported), the user asked:

> why do we need this FilterSnapshot thing at all? and FilterInput::live? why are tehre so many *Filter* symbols???

An agent answered that apps should see only `Filter`, that `FilterSnapshot` stays as internal
plumbing (stores, REQs and shared REQs need a one-instant value), and that `FilterInput` and
`FilterInput::live` should leave what `fava` exposes to apps, with `fava-feed` building its page
lists through a lower-level door, the details to be designed and reviewed. The user answered "go"
(12:21 UTC, same session). The words bear on fava and fava-feed too.

An agent then explained that a `fava-feed` page follows its relay's current request, a list that
can hold no filter: Alice unfollows Bob, routing sends nothing more to relay A, and the page's list
becomes empty. The user answered (12:56 UTC, same session), quoting that example:

> "- None. Alice's feed asks relay A for older notes from Bob. She unfollows Bob, and routing no longer sends anything to relay A. Relay A's list becomes empty, and the page asks nothing." => wouldn't that mean then that fava-feed or fava-subscriptions (whichever owns this); would then just close the subscription to relay A?

An agent then said that a subscription holds a fixed number of filters: `fava.subscribe([a, b])`
cannot grow into `[a, b, c]`, while a live field such as `.hashtags(live_tags)` covers a set that
grows. The user answered (13:06 UTC, same session):

> ah yeah, that's fine -- incidentally; is there a special limit at 2 filters in a subvscription in some way or what you're saying is that it can't grow? i.e. it can have 5, it just can't grow to 6?

The user accepts that the number of filters a subscription holds is fixed when it is made, each
filter staying live.

## fava-events

- On 2026-10-21, Codex session `01a14f98-82bf-78e0-abf7-9700003421cc`, the user required
  optimized event-to-observation matching:

  > I want to refine with you how fava-observations matches events with active observation filters; we need to ensure this is heavily optimized as this codepath will be hammered so we need some good clever optimizations, not just naively match what can be potential thousands of events per second (at bursts) coming in on the wire from relays with potentially hundreds/thousands of observers with different filters

  After the agent proposed indexed routing, prepared matching and incremental views, updated owning
  documentation and before/after burst measurements, the user said: "go ahead".

- On 2026-10-21, the user authorized implementation: "go ahead, both nonblock fava-events worker
  and replacing event facts -- do this via subagents; don't poll them, let them complete once they
  are done".

- On 2026-10-21, while requiring unfinished publication state to remain queryable without replay:
  "don't try to fucking add YAGNI bullshit, if there's an unpublished deletion deleting something and the query received doesn't query for the deletion then the deletion doesn't load and the \"deleted event\" still shows up. Don't fucking optimize so early!"

- On 2026-10-21, the user requested: "rename \"record\" to \"event\"", referring to the
  `EventChange` callback field.

- On 2026-10-20, the user identified downstream-purpose vocabulary as a responsibility leak:

  > this is why words are so fucking important; because you are saying "candidate" in a comment, which implies that the thing that uses that function will evaluate what comes back.
  >
  > THAT IS NOT A FUCKING CONCERN OF FUCKING FAVA-EVENTS!!!! It's like mentioning "purchaser" in the code of a search engine because you assume that the search engine will be used to search for something to buy. It's WRONG! fava-events doesn't know/need to know what the fuck will happen to the output it provides! it provides outputs! YOU UNDERSTAND THE FUCKING PROBLEM>!?!?!??!?!?!?!?!?

  The user then asked to audit every name, comment, function and parameter in fava-events for
  outside behavior and classified the problem as SRP. After the audit:

  > yes, agreed with all the out of scope findings:
  >
  > this needs proper fixing, not just removing the terms.

  They rejected extending that correction into a different owner design:

  > you are supposed to fixed nouns and knowledge that leaked into fava-events; why the fuck are you proposing a complete redesign of the boundaries and responsibilities of fucking fava-events?????!!

  They specified the query responsibility:

  > stop fucking calling fava-events "Events" ffs! it's called fucking fava-events! both the event cache and publications should expose an equivalent .query(filters) -- fava-core doesn't know shit about this; fava-events is the thing that makes sense of querying the different sources and providing a coherent list of the known events that match the provided filter.

  After the narrowed plan was presented, the user said:

  > Implement the plan.

  Current Codex conversation; exact UTC times and current session identifier unavailable.

- On 2026-10-16 08:50 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`, the
  user required exact-ID observations to keep a replaced event: "the one thing we want to make
  sure is that if the observer used a specific filter like ids:[1] because it WANTS the event id 1
  then, even though event id 1 is older it would not be replaced in the observer." Their example
  removes an older tagged version from a tag view when the replacement no longer matches, while
  a kind view follows each replacement. Matching the previous event or tracking actual holders
  were alternatives the user proposed, not a chosen algorithm. This narrows the earlier rule
  that replaced versions are dropped everywhere; it adds no permanent history requirement. Changed on
  2026-12-03 (see `fava-event-store`): replaced rows are hard-deleted from storage rather than kept.
- On 2026-10-17 10:45 UTC, the same session, the user chose synchronous event input:
  "Let's just keep it to sync version for now, if we want to explore mspc will do it later."
  On 2026-10-17 11:26 they proposed fava-events owning deduplication, replacement, deletion and expiry,
  with fava-observations owning live views and fava-subscriptions owning relay demands. At 12:43 they
  corrected the destination of event changes: "yes, I mispoke there; changes go to fava-observations".
  These replace the earlier assignment of observation multiplexing to `fava-events`.
- On 2026-10-17 12:43 UTC, the user specified seeding: "when seeding, fava-observations asks
  fava-events for events matching the requested filter, fava-events retrieves from the event cache
  and the publications." They approved final matching and selection in fava-observations, without a
  second large matcher in fava-events. At 12:45 they asked to "plan the implementation, remember to
  prioritize simplicity"; at 19:53 they said "Implement the plan." Agent interface choices remain
  design decisions, not additional user requirements.

- On 2026-10-16 12:10 (Codex session `01a1449d-0b92-7c62-99df-2a257ea22b1c`), the user asked:
  "my question is: $wtf does add_source even exist? the event cache and publications as sources of
  events are known... so why have it as this runtime thing that's added at any random time? this
  seems unnecessary flexibility"; also: "and what on fucking earth is \"AttachedIndex\" what the
  hell is all this garbage??!?!" These challenge the mechanism and example.
- On 2026-10-17 the user adopted the supplied "Remove runtime event-source registration" plan:
  "A previous agent produced the plan below to accomplish the user's task. Implement the plan in a
  fresh context. Treat the plan as the source of user intent, re-read files as needed, and carry the
  work through implementation and verification." The adopted plan removes arbitrary runtime
  source attachment and the standalone source contract; the optional constructor cache, ordinary
  incoming records, cache support facts and existing selection behavior stay. Shared event memory,
  lock consolidation, observation-scope changes and cache-read redesign are outside this change.
  This records adoption of the agent-written plan in response to the earlier challenge.
- On 2026-10-17 the user authorized the supplied "Remove separate ephemeral-event handling" plan
  with "Treat the plan as the source of user intent". Ephemeral events use ordinary in-memory
  records, queries and snapshot notifications; remove the separate Occurrences API outright.
  Same-id merging and notification coalescing use ordinary snapshot semantics, without an arrival
  queue. The store alone excludes ephemeral writes. This replaces the occurrence-only design.
  The 2026-10-22 observation correction above later replaces snapshot delivery for all kinds.

- On 2026-10-13 the user said: "begin". It authorizes implementation of the approved event-core
  direction; it does not approve every illustrative method name or future cache integration.
- Every event from a relay is validated on the way in, so a forged event never reaches anything, for
  any kind (2026-07-12).
- Ideally the app is able to peek into which relays each event came from; any REQ needs to be able
  to explain from which relays it received what, and the app can see the different versions each
  relay provides (2026-07-29).
- Verification happens once, at ingest: an event seen for the first time is checked before it is
  stored and before any part of the app receives it; events in the store are known to be good and
  are not validated again on the way out (2026-08-12, 2026-08-17: "sig verification MUST ONLY HAPPNE
  ONCE! ONLY AT EVENT INGEST"). A copy of an already-verified event from another relay may be
  checked by comparing its signature with the stored one; an agent asked how to check such a copy
  and the user answered "just compare the signatures, if equal then that relay sent a good event, if
  not equal skip it" (2026-08-17); a mismatch shows the relay is bad (2026-08-12, 2026-08-17, about
  NMP). On 2026-09-14 the user restated it: "only verify the event and signature if it's going to be
  ingested because it's a new" event; only a new event is verified, not even its id otherwise. The
  2026-10-10 edge-only ruling replaces any interpretation of this history that makes fava-events own
  validation.
- Changed on 2026-10-10, current conversation. The user rejected `fava-events` making a trust or
  validation decision: "From the point of view of fava-events, all events are \"trusted\";
  fava-events makes no judgement on whether an event is trusted or not -- \"trust\" is something
  that the thing that brings an event into the system to assess whether it's trusted, the moment is
  sent into fava-events that means that the event is already \"trusted\". Validating and checking
  things about an event happens ONLY at the edges, NOT throughout the entire fucking system again
  and again and fucking again!!!" The receiving input decides any checks it needs before passing an
  event on; the user clarified that this does **not** assign validation to observers. A relay
  receiver was only an example of an input edge ("somewhere around the fava-relay crate or
  something"), not a selected crate boundary. An event just built locally need not be checked again
  merely to enter the system.
- Idea, not settled: a relay that sends a bad signature is flagged in some way, the app told, or the
  relay banned (2026-08-12, left for later).
- Deleting a post removes it from the feed at once: the deletion is recorded and every open live
  query that would match the deleted event is told to remove it (2026-08-18). What the store records
  for deletions and replaced versions is in fava-event-store.
- fava-events matched by one subscription's relay request also reach every other observer whose filter
  matches, unless that observer asked for results exclusively from one relay; matching incoming
  events to interested parties must be efficient (2026-09-03).
- The algorithm matching incoming events to watchers must be properly optimized, "stress tested and
  with its performance measured"; it must not match naively against every active observer
  (2026-09-11, 2026-09-14). Every observer whose filter matches receives the event, whatever tag
  letters its filter uses (2026-09-15). The multiplexing of incoming events from different
  subscriptions to all relevant observers is the main performance measure (2026-09-14).
- The user asked when and how the costly JSON parsing, id verification and signature verification
  are gated, and whether they are gated so none runs unnecessarily (2026-09-15, a question).
- `fava-events` keeps the best known version of each coordinate in an LRU: a worse event is ignored,
  a better one goes on to the store and subscribers, and when unknown it asks the store
  (2026-09-14). It need not keep events in memory for that.
- `accept` has no duplicate result ("remove duplicate, not needed"); the user questioned its
  saved-versus-delivered result ("wtf is events.accept saved vs delivered?") and a "refused" result
  (2026-09-14).
- An agent recommended removing `Events::query` and `Events::count`, two reading methods only tests
  used (counting is gone entirely since 2026-10-22); the user said "remove" (2026-09-14). `Request::from` is not kept because a test uses it
  (2026-09-11).
- `fava-events` knows nothing about the network (2026-09-15).
- The app's own events: on 2026-09-15 the user said something, perhaps `fava-events`, asks
  fava-publications for matches as it asks the store, and fava-publications sends a new publication to
  `fava-events`' accept even before its signature arrives; the pre-signature value is an Event with
  an empty signature, and when the signed event is accepted again it is delivered like a better
  version. The 2026-09-19 agreement on one event level (see fava-subscriptions) names no path, so the
  2026-09-15 words, that fava-publications sends the unsigned Event to `fava-events`' accept, are the
  user's latest on the path. On 2026-09-15 the user also said `Publications::unsigned` "should
  definitely not exist".
- Asked about verification when a scope's `cache` is false:

  > the event verification when cache is false.... jesus christ, that's such a mundane detail, but
  > sure, yes, it can check the cache to see if the event was already validated, but ffs, this is
  > such an irrelevant detail...

  2026-10-09 21:05 UTC, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2` (see fava-subscriptions for
  the same message's other half). Shared verification may consult the cache to see whether an
  event was already validated even when `cache: false`; this grants `cache: false` neither
  historical selection nor reduction support. The 2026-10-12 correction replaces the earlier
  conclusion that the flag also excludes writes (see fava-event-store).
- The type `VerifiedEvent` must not bake in that it was verified, because the user wants the option,
  later, to stop verifying every incoming event's signature and instead sample signatures only on
  some relays (as NDK does): "why does it need to carry in the symbol that it was Verified? what if
  I want, in the future (which I will) to not verify the sig of all incoming events but instead only
  sample sig on a per-relay basis ... let's avoid the 'Verified' part in the symbol name" (2026-10-10
  09:31 UTC, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2`). A per-relay sampler is not requested
  now, only that the name must not assume every event was verified.
- Distinguishing `finalized`, `new` and `restored` admission paths for one event type is itself more
  complexity than wanted, and nothing that already crossed admission should be re-litigated: "we have
  a nostr event, that's it, we don't need to check it hashes to the right id... whatever ingested it
  has already done the checks if it was pertinent to do so -- we don't need to relitigate ids all the
  time" (same source). Checking our own signer's own produced signature is explicitly out (see
  fava-signer).
- `EventRecord`'s `imported` and `claims` fields, and an `Origin` type distinct from `Source`, read
  to the user as more complexity than they could follow, none of them something the user asked for:
  "Similarly, I trired to undertsand what EventRecord's types are for, the "imported", "claims",
  "sources", "intended" -- all this stuff seems so insanely complicated I honestly don't even
  understand it, but it surely looks insanely complicated." (2026-10-10 09:31 UTC, Pi session
  `01a11608-2203-76b7-adb6-4872f2b835b2`). "Imported" in particular names nothing the user recognizes:
  "I see some references to some 'imported' concept? I have no idea what that means; is it about an
  app like importing an export of events or something? Not sure what it is but sounds completely
  hallucinated" (same source).
- Idea, not settled: a method such as `eventRecord.relays()` returning, per relay, whether/when an
  event was seen there and the identity of whatever local publish intent put it there, illustrated as
  `{ seenAt?: timestamp or null, contributionId: ContributionId }`, where "seen" means the relay
  served the event on a REQ or returned `OK=true` for it (same source). The user explicitly does not
  know what a `ContributionId` would be and offers it only as a guess at the same unmerged draft's
  vocabulary, not as an approved type: "I don't know what this ContributionId is, I guess that's how
  you are naming a publication intent? sounds like a bad name, but not sure what it is and only
  adding here as a random guess." Field names, the timestamp/null shape and any Rust representation
  are the user's own illustrative example, not chosen syntax.

- On 2026-10-19 the user reopened ingestion design after discussing the per-event
  `read_facts` call and its `EventFacts` result. The following is a proposed direction,
  not approval of an implementation; the queue/async choice, LRUs, shortened keys and relay
  numbering are ideas, not settled mechanisms:

  > ok, this is fairly absurd. This EventFacts should probbly not exist. This can be simplified AND optimized.
  >
  > the question is, an event arrives to fava-events: what does it mean for event state? we don't know until we know how this affects the cache, but moving the logic to the cache is too heavy; the cache should remain mostly responsible for read/write/load/save.
  >
  > how about:
  >
  > 1. fava-events receives an event, it starts processing it but doesn't block its caller (i.e. fava-relays or fava-publications continue executing)
  > 2. in some way (async, or a queue or whateve is simplest/good-performance) processes those events, meaning that it checks from the cache:
  >
  > * for replaceable events -> what's the best known version of this coordinate (the event cache adapter might keep an LRU to make these checks fast and synchronous)
  > * for delete events -> retrieve the tagged events from the cache, if found, determine and apply deletions, the event cache is told "mark event id x" deleted (i.e. the event cache doesn't re-apply deletion logic based on an incoming deletion event; it's told "event x is now deleted"), perhaps the event cache adapter keeps an LRU hash of marked-deleted-ids+pubkey<>deletion event id -- the hash could be done with some prefixes or other binary optimizations like instead of the whole event id that was deleted and the whole pubkey of the deletion event id we keep like 8 bytes of the deleted event id and 8 bytes of the deleter pubkey (i.e. the pubkey in the deletion event id that said "event id is deleted". The idea here is:
  >
  > if alice publishes event 1, bob publishes event 2, then alice publishes deletion event (3) of event 1 and 2.
  >
  > if we see 1 and 2 before 3; fava-events retrieves event 1, 2 -> both are in the cache, event 1 is marked as deleted, event cache deletion lru hash gets added "event1:alice" = event3
  >
  > if we see 3 before 1 and 2; fava-events retrieves event 1, 2 -> none are in the cache, event cache deletion lru hash gets added "event1:alice" = event3, "event2:alice" = event3, when event 1 and 2 arrive the hash is checked for each tagged event and the deletion event's pubkey: "does event1:alice" exist? yes -> marked as deleted, "does event2:alice" exist? no -> store event 2's in the cache without marking as deleted.
  >
  > this lru thing is just one idea, maybe not a good one, but we need to do this kind of check of "has this event been deleted?" in a careful way since we need to apply this to every incoming event, 99.9999999% of events are not deleted, and we need to be pragmatic in this check; it would be totally acceptable for example, for a deleted event that we've seen its deletion befoe we've seen what was deleted, to even show up in an observation momentarily, it wouldn't be ideal, but what I'm saying is that optimizing for not adding crazy performance implications or lag to apps is more critical than a false negative every once in a while.

  The next message continues the same exploration:

  > the other thing I was thinking is that we shouldn't check "does the event cache have this event"; we should just tell the event cache "this event exists" and when it comes from different relays it doesn't matter, and maybe the event cache can keep like some kind of high performance thing where it keeps track of all relays it's ever seen and gives them some sequential number or something and we just add on the event cache "event id x has been seen on relay x" or something like that, but fava-events shouldn't need to know apriori "in which elays has this event been seen?" before sending it to the event cache, it just always sends it to the cache and the cache might track it in some table or something

  2026-10-19, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC
  message times unavailable. This reopens the 2026-10-17 synchronous-input choice above;
  no replacement processing mechanism has been chosen. The same direction constrains the
  fava-event-store: fava-events interprets deletion, the cache receives the result, and prior relay
  history need not be read before recording another event–relay association.

- The user clarified the optimization priority and requested exploration and proposals:

  > yeah, no, of course that needs to be heavily optimized, that's what I was saying, that a false negative is preferrable to that performance impact you are describing; so the question is what optimizations do we put in place to make that as fast as possible; some of the things I've described earlier like the deleted keys, the lru of coordinates for best-known replaceable events, all that is stuff I'm proposing to make this optimized, but what I want from you is to riff on them, explore, propose, think, research, etc etc and give me your proposals of how to make this pragmatically optimized

  2026-10-19, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC
  message time unavailable. The deleted keys and coordinate LRU remain proposed mechanisms;
  the request is to explore pragmatic optimizations, not to implement a selected design.

- The user corrected the timestamp and batching rationale, and asked about scans and SQLite
  representation:

  > right, where we saw the event is added in a different table, right? good, the event doesn't need to "update its timestamp", not sure why that would be the case we say "event id X arrived" -- the timestamp (created_at) doesn't change; the event id hashes it.
  >
  > about the batches; sure, sqlite recommends grouping writes... that sounds good, but that 100% sounds like something the specific sqlite cache adapter cares about; fava-events shouldn't be designed because ONE specific adapter's database engine prefers batches... not that fava-events shouldn't work in chunks/batches, but the reasoning to make fava-events work that way can't be because sqlite prefers that.
  >
  > about removing the other scans; not sure what those are about: ""- Targeted cache lookups currently walk pending writes"? wdym? "- Affected observations reseed their results" -- why?
  >
  > * also, the sqlite adapter should probably not store the event as a json thing that needs to be decoded after the fact, right? it should be decoded once and stored as such?

  2026-10-19, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC
  message time unavailable. An agent had described separate event and event–relay rows.
  The user distinguishes event–relay associations from immutable `created_at` and rejects SQLite's write
  preference as a reason to batch fava-events processing; batching itself is not rejected. The scan
  and reseeding statements are agent claims the user asks to have explained. The decoded-storage
  question proposes a direction, not a selected schema or implementation.

- The user then settled the association, processing-owner and deletion-refill constraints:

  > "the time it was observed on a relay" would not go on the events table; it would go on the table that keeps events<>relays, right?
  >
  > "Events has a separate possible reason to process chunks: several arrivals may affect the same observation" => sounds like that 's a reason for fava-observations to work in chunks
  >
  > "Seeing unsaved updates is necessary. Searching the queue isn’t. The cache should index pending state by event ID and coordinate" => Agreed
  >
  > "an observation shows the newest 20 events; one is deleted; it needs to fetch number 21" => No, just leave it at 19. Just because we had 20 and then one of them is deleted shouldn't trigger adding more to reach the arbitrary 20. YAGNI.
  >
  > "and sightings separately" -> yes, different table, but for the love of god don't call it "sightings" -- sounds like its from X-Files.

  2026-10-19, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC
  message time unavailable. An agent had suggested fava-events batching for observation work,
  indexing pending cache state, and fetching another result after deletion. The user assigns
  observation-oriented chunking to fava-observations, agrees to pending indexes by ID and coordinate,
  and rejects deletion-triggered refill. The relay observation time belongs to the event–relay
  association, separate from the immutable event timestamp. The rejected agent term appears
  only in historical quotations. These constraints do not authorize implementation of the
  overall ingestion redesign or choose table names or a processing mechanism.

- The user authorized updating the documentation to represent the target design:

  > update the README of each crate you'll modify (it should represent the target of the design) as well as any docs that would need to be updated.

  2026-10-20, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC
  message time unavailable. This authorizes documentation execution for the ingestion design
  discussed above. It does not authorize Rust implementation or turn agent mechanism choices
  into quoted user requirements. Prior questions and proposals retain their recorded provenance.

- The user corrected the README presentation and requested a consumer-facing rewrite of fava-events:

  > the readmes dont follow the guideline I want -- rewrite the fava-events readme following $write-readme -- ensure the readme.md reflects what we are targeting, not what it currently is; write assuming the proposal we're working with has already been fully landed.

  2026-10-20, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC
  message time unavailable. This changes the README presentation: describe completed target
  behavior in the present tense. It does not authorize implementation or change the target's
  ownership boundaries. Other crate READMEs are outside this bounded rewrite.

- The user corrected the crate's narrative name:

  > why do you keep calling fava-events "Events"? use the fucking crate name!!!!

  2026-10-20, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC
  message time unavailable. Use `fava-events` for the crate. The later correction under Names
  applies this everywhere; the earlier README-only interpretation was too narrow. Actual Rust
  identifiers such as `Events::new` retain their API spelling.

- The user required the README to stay within the crate's own knowledge and contract:

  > * use the memory adapter
  >   when persistence is
  >   unnecessary
  >
  >
  > why are you saying something so up-to-the-user in the readme???? does this crate know about the different cache adapters that exist or might exist in the code? if it doesn't know about something in the code then it shouldn't be mentioned in the readme!

  The next message rejects the same boundary violation in output-callback guidance:

  > "Connect it to
  >   Observations to drive live views"
  >
  >
  > same bullshit.... why is this readme telling the reader what to do with it and what to connect it to??!?!??!

  2026-10-20, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC
  message times unavailable. Describe what `fava-events` directly requires, receives and emits.
  Do not choose cache implementations, name reverse consumers it does not know, or prescribe
  application assembly in its README. The corrections apply to the complete owning contract,
  not only the two quoted sentences.

  The user also rejected the same violation in the README opening:

  > your changes still literally include mentioning other crates... "fava-observations  uses its
  >   changes to maintain filtered views"
  >
  >
  > why the fuck is that in this readme??!?!??!!

  2026-10-20, same session. The owning-contract correction includes the opening, not only
  constructor guidance and examples.

- After agreeing on the owning-contract README corrections, the user authorized the update:

  > $write-readme ok, update it

  2026-10-20, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC
  message time unavailable. Applies the supplied `write-readme` guidance: the subject's own
  view, direct known dependencies, positive contract descriptions, omitted routine imports,
  and representative consumption of the main output callback. It adds no product API or
  runtime implementation authorization.

- The user proposed a concise introduction and responsibility bullets, conditional on accuracy:

  > I think something more like:
  >
  > fava-events receives incoming events from different sources and reconciles the internal state of events that will flow through the system. It's reponsible for:
  >
  > * replaceable event best-version
  > * deduping
  > * hydrating relays where each event was seen and when
  > * deletiong and expiration
  >
  >
  > if this is accurate and correct; update the readme accordingly

  2026-10-20, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC
  message time unavailable. Requests that opening style after checking its ownership claims.
  The conditional wording does not itself move additive storage merging from the supplied cache.

- The user required completing the agreed owning-contract corrections throughout the README:

  > also, did you apply the fixes that you were supposed to apply to the fava-eevents readme we agreed on later??? I still see some descriptions of what other crates do within the fava-events crate that don't belong there at all -- did you apply $write-readme or what?

  2026-10-20, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC
  message time unavailable. The correction covers the whole artifact, including descriptions of
  direct dependencies' operations that are not `fava-events`' own interface contract.

- The user authorized the reviewed output clarification and a broad explanation of processing:

  > ok, update it; and do add the high level explanation of how the internal works to have a very broad understanding -- and update the skill to include this type of explanation

  2026-10-20, Codex session `01a158ac-9f41-7da3-9148-3f5aa89e5406`; exact UTC
  message time unavailable. Update the fava-events README and the write-readme skill to include a
  high-level explanation of how the subject works. The earlier request to describe the target
  design as already landed still holds.

- The user asked to rename the Rust type:

  > rename "Events" to FavaEvents -- commit the change

  2026-10-21, current Codex conversation; exact session and time unavailable. The Rust type
  `fava_events::Events` is now `fava_events::FavaEvents`. This renames the type only; behavior is
  unchanged. It replaces the earlier note above that `Events::new` retains its API spelling.

- The user authorized both ingestion implementation slices:

  > go ahead, both nonblock fava-events worker and replacing event facts -- do this via subagents; don't poll them, let them complete once they are done, I want to refine with you how fava-observations matches events with active observation filters; we need to ensure this is heavily optimized as this codepath will be hammered so we need some good clever optimizations, not just naively match what can be potential thousands of events per second (at bursts) coming in on the wire from relays with potentially hundreds/thousands of observers with different filters

  2026-10-21, current Codex conversation; exact UTC time and session attribution unavailable.
  Authorizes the nonblocking fava-events worker and replacing the broad event-facts exchange.
  Optimizing active-observation filter matching remains a separate design discussion.

- Events are looked up by ID through fava-events (2026-10-23, Claude Code session
  `6f7b4939-1cfc-4c6b-9853-a082f046cdee`, forked side conversation, mid-turn). At 11:46 UTC the
  user floated it, marked as exploration ("I'm exploring -- maybe these are not good ideas; don't
  just agree"):

  > the consumer would directly manage retrieving the event object directly with something like fava.event(<event-id>) which would retrieve the object via fava-events and thus fava-events is able to know all the events that are currently in memory anywhere

  The agent proposed instead that fava-events keep a map from event ID to a weak reference, so an
  event alive anywhere is returned as the same `Arc`, with a by-ID getter reading that same map. At
  12:00 UTC the user answered: "sounds good about the alternative you propose for fava.event()
  lookup."

- The cache write and the change message are one type (2026-10-23, Claude Code session
  `6f7b4939-1cfc-4c6b-9853-a082f046cdee`). Asked to fold the cache's write struct into the
  resolved change message, at 19:41 UTC the user answered:

  > one type, fold it

  `CacheWrite` is folded into `EventChange`; there is no alias or second struct of the same shape.
  (The 2026-08-30 "Yes, fold it in." in this ledger is about something else.) The same day the user
  also said what the cache keeps for relays (see fava-publications).

  On 2026-11-25 12:23 UTC (Codex session `01a21265-d90a-7800-ab5b-895af0b56847`), the user
  authorized the plan for fava-events to supply resolved deletion markers to the cache.

  > ok, implement the plan using whatever speckkit command is needed

- A known event id loads the held event (2026-11-01, Claude Code session
  `467915fe-4232-47ca-a9ab-07130e65d4b1`; exact UTC time unavailable). Asked whether, when an event id arrives and is already known, the event should be
  loaded from the cache, the user said:

  > so when an event id comes in and we already know that event id we should instead load the event from the cache, right?

  and, about the known-id check in `accept`:

  > definitely when we check the event cache for "do you have event id x" it should load the actual event instead of dropping it

  This changes the earlier "verify only a new event" ruling (2026-09-14): an arrival whose id is
  held does not bypass checking by its own body; the held event stands in for it.

- Compare the signature of a known event id (2026-11-01, Claude Code session
  `467915fe-4232-47ca-a9ab-07130e65d4b1`; exact UTC time unavailable). About "Signature
  comparison", the user said:

  > "Signature comparison" => we can just compare the string of the validated event, right?
  >
  > i.e. first time we see an event id we validate it's sig, second time we see the same event id we compare that the string matches

  The held event stands in only for an arrival whose signature equals the held one (A54); the
  comparison is on the parsed signature.

- Batching the worker's work (2026-11-01). The user asked:

  > would it make sense to turn the work the worker does on fava-events' accept into batches? instead of one-by-one into loading everything that is currently waiting to be processed

  A question; no batching was requested. It is read with the 2026-10-19 ruling that SQLite's
  preference for grouped writes cannot justify fava-events' processing shape.

## fava-subscriptions

- On 2026-10-17 11:26 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`, the
  user proposed `fava-subscriptions` receiving observations that require relay work, using routing
  and managing per-relay demand. At 12:43 they confirmed changes go to `fava-observations`, which
  owns final matching and selection. This changes the earlier assignment of the whole event level
  to fava-subscriptions; the app still observes ordinary matching events from all sources.

- On 2026-10-17 the user authorized the supplied "Remove separate ephemeral-event handling" plan
  with "Treat the plan as the source of user intent". fava-subscriptions exposes ephemeral records through
  its existing retained record-observation lifetime; remove its Occurrences wrapper with no alias.

- On 2026-10-07, correcting a proposed publication-specific input:

  > right, so in that sense "RetainedEvents" is a too narrowly defined concept; fava-subscriptions multiplexer doesn't care what's the source of an event coming in; so in whatever mechanism an event that comes from wire -> fava-relay -> ..... -> fava-subscriptions and then gets multiplexed into the relevant observers, then the event cache should behave in the same way; not a different "Retained" event type... it's just an event being loaded from a place, isnt it?

- The app asks for events; the library deals with relay hints, outbox, cache, replaceable versions
  arriving out of order and deletions, and a newer version "would just replace in the reactive
  livequery the new version" (2026-07-12, in the earlier NMP work).
- Queued publications are read through the ordinary read. The user first floated a separate way to
  query what is waiting in the outbox (2026-07-26 23:12); 23 minutes later the user said a separate
  reader "creates a second path", that the live query "must already serve stuff from the pending
  items", and that pending publications behave "exactly like a relay", "just another entity (like a
  relay) that sends us an event" (2026-07-26, an instinct open to push back). Restated for fava2:
  "there is no 'pending_projection', there is no 'shiould this publication be shown' -- that's
  always a YES!", signed or not a publication is "the exact same code", and "there is no special
  path for watch/query/count.... everything is the same!" (2026-09-19). An agent restated this as
  one event level that every admitted publication enters at once, which `query` reads, `watch` follows and subscriptions follow while adding relay demand; the user agreed and
  said to simplify and delete the unneeded machinery ("simplify all this garbage", 2026-09-19).
- One way of querying (see Product): the only one-off read path serves every caller, a publisher
  included, with the same semantics as subscriptions (2026-08-15); a live read and a one-off read
  "should behave in the same way" (2026-08-15).
- An agent said the next piece to design was what a subscription's current value returns: results
  easy to use without making the app follow every discovery step, where empty results must not hide
  loading or failure; the user answered "ok" (2026-09-06). The "ok" accepts that as the next topic;
  it states no rule of its own.
- An event waiting for its signer is visible to every matching read with the right author
  (2026-08-12, 2026-09-03, 2026-09-10: "unsigned publications need to be included"). The
  pre-signature value "MUST be called Event" (2026-09-15); its placeholder signature is in
  fava-publications, and how it reaches observers is in fava-events.
- A read never requires a limit: an agent said group content queries require an explicit bounded
  limit; the user answered "huh?! requires a limit?! why?!" and "this is outright WRONG -- remove
  it" (2026-08-26, predecessor); remove `.limit()` from examples (2026-08-24).
- Pagination: asked whether the specification captured feed pagination (2026-09-03); on 2026-09-07,
  asked what to exclude from the first API contract, the user ruled pagination out of scope. In NMP
  the user had said an app wanting more backfill sends queries itself, and "let's not do any
  automatic negentropy, at least not for now"; apps that need a lot of syncing "can explicitly
  demand negentropy syncing" (2026-08-19).
  The 2026-10-29 request for a feed crate, with pagination, changes the 2026-09-07 ruling (see
  fava-feed).
- A read that asks no relay still receives whatever other subscriptions bring in: "it should be
  possible to show a query that never initiates any subscription on a relay but that shows stuff
  coming in live from other subscriptions" (2026-09-07; again 2026-09-10, 2026-09-11, 2026-09-14,
  2026-09-17); an app can "passively observe what comes in" without registering REQs (2026-09-07,
  2026-09-11, 2026-09-15); with relays and cache both off, a subscription still receives new events
  that other subscriptions bring in (2026-09-17).
- `watch` is `subscribe` with a scope that places no relay demand: a different code path "is a bug",
  `watch` "should literally just be syntactic sugar" that just sets the scope to not demand anything
  from relays (2026-09-15).
- Per-relay reporting: report outcomes, not labels, including which relays a query maps to and with
  what a relay rejected the REQ (2026-09-07; see Product). Subscribers, routers included, know when
  a relay sent EOSE (2026-09-04). An app knows when a subscription has EOSEd or been closed, on
  which relays it ran and its status on each, "in EOSE" or "waiting for the relay to come online"
  (2026-09-14), and the filter each relay received (2026-09-14, directional pseudocode
  `sub.relays[0].filter`). On 2026-09-10 the user said a REQ is sent or pending, with no connecting
  or writing state, and "did it send EOSE?" "is not a state, that's a flag on the query"; on
  2026-09-14 the user sketched both `sub.relays[0].status (eosed)` and `sub.relays[0].eosed ===
  true`, so whether EOSE is a state or a flag is not settled. In NMP the user slightly preferred
  wire filters as diagnostics only (2026-08-17); the fava2 statements put them on the subscription.
- The subscription asks "what relays do I need?" and the answer streams in, relay by relay, each
  with its rewritten filter (2026-09-09, 2026-09-14); a subscription places demand on each relay as
  routes arrive, each routed relay's filter as a demand on that relay, and releases it when no
  longer running (2026-09-09, 2026-09-15); cached matches reach the app independently of routing
  (2026-09-09). The user endorsed an agent's architecture document on relay and REQ demand: "this is
  how things should work" (2026-09-09).
- fava-subscriptions own no network machinery (2026-09-15); the scope says whether relays are used (see
  fava-scope). Nothing reads events from a relay REQ directly (see Relays). The only valid architecture:
  `fava.subscribe(<filter>)` registers with the events owner, is backfilled from the store, then
  observes and receives what matches while open (2026-09-14).
- Change feed: noticing what a subscription just received should be "a VERY normal process for ANY
  subscription", fixed on the subscription side, not with bookkeeping in each consumer (2026-09-10
  11:59). An agent proposed a `changes_since` revision diff; the user said to remove it, asking "how
  is that not just a fucking feed that gets drained whenever a subscription emits some fucking
  signal???" (12:07). At 12:11 the user kept the question out of the routing work then being
  written: the outbox router was to "do the stupid recomputation internally", and how subscriptions
  work would be taken up "somewhere else in a different session". The user took it up the same
  evening ("a good moment to attack how subscriptions should actually work", 20:21), leading to the
  model agreed at 21:09 (see fava-live: «Signals, in order…»). The 12:11 arrangement was an
  interim for that routing work; the 11:59 requirement was not withdrawn.
- The user rejected keeping several ways of receiving events (2026-09-14); asked whether a
  subscription should be only the stream, the user answered that the agent was to make things
  cohesive, not add hacks, without choosing (2026-09-14).
- In NMP an agent asked whether `observe()` should hold its subscription as soon as it is called or
  only once the app starts collecting; the user ruled "the lazy version is wrong" (2026-08-19).
- "no backwards compat" for the change to queries, routing, subscriptions and relays (2026-09-06).
- Idea, not settled: observing several queries, each with its own relays, as one feed (2026-08-24);
  `fava.scoped(..).query(..)` as the request form, "is it a bad idea? maybe it is, I don't know"
  (2026-09-07); closing an ids-only live read once all ids are held, "very unimportant"
  (2026-08-15).
- Rejecting a drafted "composed read finish" gate:

  > whether a relay eose's before the cache serves the event it had it doesn't matter, an event
  > comes in from some source, most likely the cache since it would be way faster, if the relay
  > sends a different event with a higher created_at on the same coordinate then a replaced event
  > is issued to the observer. This is pretty obvious; there is no "composed read finish" --
  > events are just streamed into the observer as they arrive.

  2026-10-09 21:05 UTC, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2`. There is no state that
  waits for matching, cache or app consumption to finish before a relay's EOSE is reported; a live
  observer keeps receiving source observations and ordinary coordinate replacements as they stream
  in, from whichever source (commonly the cache, as the faster path, named as an example, not a
  measured guarantee) delivers first. Adjacent (events): the same message's answer on verification
  under `cache: false` is recorded there.
- `fava-subscriptions` ("subsc") is named explicitly in the per-symbol Rustdoc request quoted in
  Verification (2026-10-18).
- Ending a subscription that is still held. 2026-10-28, Claude Code session
  `4ed5a496-1d85-48f1-9b3e-c63d68aac70a`:

  > I think subscriptions need a close() to be explicit, so that a demand on a subscription can close at any point, even if the thing is still refed in memory

  (12:58 UTC). An agent then asked what close ends: (a) only the relay REQs, the subscription
  still reporting matching events that reach the event cache by other means, or (b) everything:
  REQs released, events stopped, no requests left, EOSE reading closed. The user answered:

  > I think we should have a close() for option a and a stop() for option b

  (13:00 UTC). This changes an earlier agent decision, made without the user, that a
  subscription ends only by being dropped.
- Reusing recent relay checks, change of direction. On 2026-09-12 the user decided there is no
  support for it at the primitive level, only the outbox router's own memory, and said "We might
  revisit this decision later" (see fava-routing). On 2026-10-28 and 2026-10-29 the user revisited
  it. Claude Code session `e04fdd86-f6a6-4458-91a2-52ebb55e603a`, 2026-10-28 12:26 UTC:

  > is there a way to express a subscription that checks the relays only if we haven't asked the relay in the past x time?
  >
  > for example
  >
  > t+0: sub1 = req kinds:0, authors:[alice]
  > * fava checks cache: no matching event
  > t+1: relay1 sends event1 and sends EOSE
  > t+5: sub1 is closed
  > t+5: cache marked event1 seen at t+5 (since any replaced event of event1 after EOSE and before we closed sub1 would have been sent to us)
  > t+10: sub2 = req kinds:0, authors:[alice] if last_check > 7
  > * fava checks cache: matching event, provide back to the observer
  > * cached event found at t+5. 10 (when sub2 asked for the event) - 5 (when we know we had the best version relay1 had at that time) > 7 (what sub2 expressed it was willing to tolerate as "staleness") -> don't ask relay1 for a new one

  An agent answered that nothing does this, cited the 2026-09-12 decision, noted that 10 − 5 = 5
  is under 7 (the conclusion holds, the ">" is backwards) and asked whether to reverse the
  decision. 13:38 UTC:

  > I don't think it should be fava-relay directing that
  >
  > it might be fava-subscriptions. Might.
  >
  > I'd imagine it as
  >
  > fava.subscribe({ kinds:[0], authors:[alice,bob,carol] }, { accepted_staleness: 3600 })
  >
  > alice is on r1
  > bob is on r1,r2
  > carol is on r1,r3
  >
  > *something* (dont know what should keep state yet) knows we last check:
  >
  > alice on r1: 10 seconds ago
  > bob on r1: never checked
  > bob on r2: never checked
  > carol on r1: 1 day ago
  > carol on r3: 1 day ago
  >
  > so we'd send:
  > r1 req for bob,carol
  > r2 req for bob
  > r3 req for carol
  >
  > I dont think this should go on a scope tbh

  An agent asked three questions: what a check is keyed on, whether checks survive a restart, and
  whether regular events would get a `since:` instead of a skip. 2026-10-29 12:15 UTC:

  > 1. I'm not sure, what do you suggest? perhaps it could be a combination of all values like kinds:[0], authors:[alice,bob], the key woulkd be 0:alice and 0:bob, for kinds:[7], #e:[1,2] the key would be 7:1, 7:2?
  > 2. ideally yes, this should probably be a separate way where we store this as it's a new primitive? not sure, I'm ok with skipping making these checks survive restarts.
  > 3. I think we should only support replaceable events (so yes, the kind-7 example before wouldn't go), later adding a since: would be good, but let's focus on the replaceable events for now?

  The user asked what splitting a mixed filter meant ("wdym?", 12:18 UTC). An agent explained
  that `{ kinds:[0,1], authors:[alice,bob] }` with `0:alice` checked would have to be split into
  two filters, and proposed the simpler rule: no splitting, a mixed filter is sent whole. 12:22
  UTC:

  > yeah, I think that's fine
  >
  > we obviously also need to key on the relay, right? so it wuld be r1:0:alice so a check on r1 10 seconds ago doesn't affect a check on r2

  What holds now: a subscription can say how stale a relay check it accepts, as a per-call option
  on `subscribe`, not on the scope; fava-relay does not direct it; a relay is asked only for what
  was not checked there within that time, as in the r1/r2/r3 example; a check is keyed on the
  relay and the replaceable event's kind and author; only replaceable events are supported (a
  `since:` for regular events is an idea for later); checks need not survive a restart; a filter
  is not split. Where the state lives was left open ("it might be fava-subscriptions. Might.").
  This changes the 2026-09-12 "no support for it at the primitive level".

  The agent then asked four calls. 2026-10-29 UTC, in order:

  > second method

  (the options go in a second subscribe method; `subscribe` is unchanged)

  > LRU configurable; 100k is a good default

  > Accept the gap, yes, that's a bug that we should fix at the fava-relay level, but we'll do that later ... basically if a fava-relay will send a subscription with items in a filter that exceed its limit it should split it in multiple REQs, for fava-subscriptions this will happen transparently

  (tracked as `fava2/fava-relay-splits-reqs-whose-filter`)

  > yeah

  (to: an addressable kind without `#d` records nothing)

Per-relay conversation instead of one `eose()` (2026-11-02, Claude Code session; exact id and UTC
message time unavailable). The user, on a single rolled-up EOSE for a subscription:

> I'm more and more inclined to think that a single eose() is not justified, as it masks things that shouldn't be masked

and of a subscription that never reads as caught up:

> eose() stuck at Waiting is NOT acceptable

This changes the 2026-10-28 approval of `Subscription::eose()`: it is removed, and the subscription
reports each relay's `EOSE` and `CLOSED` through callbacks. Of a callback for `CLOSED`, answering
an agent: "on_closed -> yes". Of a callback for a relay that is not asked because a recent check
covers it:

> Maybe on_skipped?

> worker; on_skipped can repeat

(it runs on the worker and can run again). The shape of the call:

> .start() determines that whatever was provided via all the chained-methods should start taking effect; nothing happens until .start() is called!

What holds now: `subscribe` is a builder whose chained methods take effect at `start()`; the
callbacks are `on_event_seen` (the verified event and the relay, see below), `on_eose`, `on_closed` and
`on_skipped`; the staleness option is a method of the builder. Late joiners get no special
treatment (see fava-relay and fava-relay-pools). For `fava-feed`:

> fava-feed should proviade a "don't group me with other subsciptions" and that's it, something like subscribe(....).groupable(false) -- so fava-feed is never "late-joining"

So a subscription can ask not to be grouped with others (`groupable(false)`; grouping stays the
default).

On what `on_event_seen` hears (2026-11-02), agreeing with "a forged event never reaches anything"
(2026-07-12, above):

> we moved all callbacks to the worker, right? should on_event_seen still be: 1. called from fava-relay instad of fava-events? 2. be provided solely as the event id instead of the full event? I mean, if on_event_seen won't be called until fava-events has processed the event anyway (i.e. we've verified it) we can call the on_event_seen afterwards

So `on_event_seen` runs after `fava-events` handled the event and hands the app the verified event
(recorded as [relays](specs/relays.md) A50).

The user on gaps in this work (2026-11-02):

> no more questions; any gaps solve them and implement, cleanly and completely and comprehensively ... don't let bikeshedding creep in, use common sense

The user asked for a subscription that closes at a relay's `EOSE` (2026-11-07; session id and
exact message time unavailable), and for a proposal of how and where:

> we need to be able to set fava.subscrbe(...).close_on_eose() which should close the subscription when a relay responds with EOSE (instad of keeping the subscription open). Ideally at the relay level so if the subscription is sent to 3 different relays, if relay1 EOSEs immediately and relay 3 takes more time, relay1 closes it without relay3 making relay1 wait.
>
> give me a through and clean proposal on how this would be implemented and where

He asked whether nested subscriptions can choose it too:

> nested subscriptions could also hva their own .close_on_eose() if the app chooses that right?

An agent explained that the policy goes to `fava-subscriptions`, because it owns the per-relay
requests and remembers that a relay finished while filters or routing change, so finished work
stays closed and new work runs, and that `fava` passes the policy down. The user accepted:

> ok, fine

What holds now: `fava.subscribe(filter).close_on_eose().start()` ends each relay's request at that
relay's `EOSE`, independently per relay; a nested subscription opts in on its own builder.

## fava-publications

- On 2026-10-24 the user answered **"go ahead"** to the proposal to add live publication
  progress: waiting for a signer, signed or signing failed; pending, accepted or rejected
  delivery per relay; completion or cancellation. The approved sequence starts with a
  README/API proposal and independent review, then implementation through fava-publications,
  the scoped fava API and the existing publication-progress demo. These describe the preceding
  assistant proposal as approval context; the user did not prescribe its API types or storage.
  Current Codex conversation; exact UTC message time and session attribution unavailable.

- On 2026-10-21 the user rejected restoration replay and assigning deletion interpretation to
  fava-publications: "no, that's not fucking up to publications to decide how deletions work ffs! IT MUST NOT FUCKING REPLAY SHIT!"

- Publishing is offline-first and optimistic (2026-07-25, predecessor).
- A pending publication is read through the one ordinary read path and is always shown, signed or
  not (see fava-subscriptions).
- The user first thought a publication should "probably not even be invoked until a signature has
  been gathered", unsure (2026-09-04); on 2026-09-10 the user required unsigned publications to be
  included. The later statement holds.
- The app says "here is the event, roughly, that I want" and missing fields (created_at, pubkey, id)
  are filled in (2026-07-28, predecessor). The input is an event builder, not "unsigned" or "draft";
  it demands the kind; apps can set created_at and arbitrary tags, "ANYTHING" (2026-07-28,
  predecessor). Apps can bring in any event payload, tags, content and created_at included
  (2026-09-03, predecessor).
- Who the author is, and how the account is named, are in fava-signer and fava-scope (see fava-signer).
- An app can publish any exact signed event as it is, including someone else's, to a relay it
  chooses (2026-07-28, predecessor); a publish takes an event builder or an already signed event
  (2026-08-17, predecessor).
- Asked whether `fava.publish()`, which took only an event, should change, the user answered:
  "fava.publish() is supposed to take an event builder and finalize it... and this should be
  based on an event builder..." (2026-11-05).
- fava-routing keeps working "at publish time, including after a crash" and when coming back online
  (2026-07-28, predecessor). By default a publish is routed, and an app can give exact relays (see
  fava-routing).
- fava-publications does not know about routers: it asks for routes and gets relays, whether 1, 3 or 5
  routers answer, with or without fallback (2026-09-10); publishing is not concerned with how to
  route (2026-08-18, predecessor). The user asked about removing stored router reasons and any
  legacy decoder for them ("I don't want any legacy bullshit", 2026-09-10; "is legacy stuff still in
  the code?", 2026-09-14); an agent described removing the stored reasons, and the user answered
  with a proposal command for "the removal" (2026-09-14). What routers may report is in fava-routing.
- The publish flow is its own owner ("nmp-publish should become its own crate", 2026-08-18,
  predecessor; strong pushback against keeping it in an engine, 2026-08-17, predecessor). The user
  asked "why can't fava.publish() simply call onto fava-publications crate", sketching, as "a
  gross/coarse example, not to be taken literally", the publications crate asking for routes,
  demanding each relay and publishing on it (2026-09-10). An agent then proposed redesigning a
  publication as one complete operation; the user answered "Yes!", with notes (2026-09-10).
- A publish that can never be sent anywhere errors immediately (see fava-scope).
- A publication's persistent work is kept ("of course it should be persisted", 2026-07-28,
  predecessor). Persistence guarantees can be loosened and progress need not be rescued (2026-08-18,
  predecessor); what a persistence error may lose, and that offline-first is needed while "faulty
  disk protection" is not, are in Event store. "The transactional guarantee of 'publish this' is NOT
  needed" (2026-08-19, predecessor). "I didnt say kill durable publish": items are written somewhere
  durable but kept in memory; they are a handful (2026-08-19, predecessor). Attempt tracking is
  "completely yagni" (2026-08-19, predecessor).
- Where publications are stored: idea, not settled, "just be a json file or something like that"
  (2026-08-18, predecessor); "something simpler than the redb thing?" (2026-08-19, predecessor);
  "redb doesnt NEED to go ... it's a research task" (2026-08-19, predecessor). For fava2 the user
  first answered "no adapter needed for publishing queue storage" (2026-09-04 09:26), then called
  writing straight to the database "a massive coupling" (2026-09-04 09:34); the later holds:
  publishing writes through a storage adapter. On 2026-09-23 the user asked why a publications
  crate is still kept, "if I said that ... shouldn't exist or whatever the fuck I said". Decided
  2026-09-30: "publications has a redb adapter??? I don't want that, I want a fucking very simple
  little nothing file that keeps this kind of stuff, not some lmdb shit". The later holds:
  publications are kept in a very simple file.
- Naming the store: "I don't like 'publications store' ... it's more like 'unpublished queue store'"
  (2026-09-07), then "How about 'PublishQueue'?" (2026-09-07). Open.
- No schema versions: "just flatten it all to 1" and "it's all version 1 until any of this crap is
  usable" (2026-09-01, predecessor); no schema changes or compatibility code (see Product). The
  store's schema check is in fava-event-store.
- Retention: idea, not settled: a finished write "should be deleted" once executed on all its relays
  (2026-08-15, predecessor, "I think ... feel free to push back"). An agent's point was that an app
  can ask what happened to a post after it finished; the user agreed, in the cheap version: once
  final it "collapses into whatever was the result" (2026-08-18, predecessor). For fava2: keep
  unpublished items until the app removes them; for published ones "just keep a receipt in memory
  that doesn't surive restarts"; provide a signal so an app can show a button with events waiting to
  be published and let the user act on each (2026-09-07). On 2026-10-01 the user changed the durable
  cutoff to terminal in any way: "yes, the publication should just persist advances in state, but
  once it becomes terminal in some way we don't keep persisting it". This replaces published as
  the cutoff; it includes stopped and failed publications. In-memory results remain distinct from
  the unfinished durable queue. How an app removes an unfinished item is open.
- The publish queue's store also serves matching events to subscriptions; the unsigned event is not
  in the event cache but stays in the unpublished store (2026-09-07). Changed on 2026-10-23 by the
  next entry; the cache now holds unfinished publications.
- Unfinished publications go into the event cache (2026-10-23, Claude Code session
  `6f7b4939-1cfc-4c6b-9853-a082f046cdee`). At 15:15 UTC, while reducing `FavaEvents::query`, the
  user floated it: "perhaps a pragmatic approach would be for the cache to also receive the
  unpublished events as well, that way it doesn't need to read anything, or anything like that from
  the unpublished queue? I don't know, I want to make things simpler/pragmatic." An agent advised
  against it, because it contradicted the 2026-09-07 ruling above and the cache would need a way to
  retract an event that never publishes. At 15:21 UTC he answered: "deleting an event from the cache
  that has no relays backing it => hard-delete.... easy." and "but it contradicts your own earlier
  ruling" => so????. At 15:27 UTC he gave the flow:
  "alice publishes event 1 / immediately goes in the event cache with relays = [] -> this is what
  makes event 1 show up on the observations that match it / the event starts being published to
  relay 1 / meanwhile alice stops the publishing of event 1, fava-events tells this stoppage to the
  event cache: the event cache sees event 1 is on 0 relays: hard deletes it -> observers are
  notified to remove event 1 / relay 1 confirms that it was published; fava-events is told "event 1
  was seen on relay 1" -> fava-events tells observers and the event cache about the incoming event,
  as normal, it shows up in observers that match its fitler; event cache adds event 1 to the cache
  and associate it with relay1." (the slashes mark his line breaks). This overturns the
  2026-09-07 ruling. An agent then noted that stopping a publication that is a deletion leaves the
  deletion markers it added, and proposed that the cache also remove those markers when it
  hard-deletes the deletion event; at 15:28 UTC the user answered: "yes, the small fix is right".
- A DM published offline when no DM relay list is known for the recipient is a failure that cannot
  be known at acceptance time, like a publish to a relay that does not exist; the app must be shown
  "we were trying to publish to relay X and it didn't work" or "we were trying to route this event
  but it didn't work" (2026-07-28, predecessor, answering an agent's questions on NIP-17 routing).
- An app must be able to know which relays accepted and which rejected, and why (2026-07-29,
  predecessor), see "published to relay 1, 2 thus far" (2026-08-11, predecessor), and simply know
  what is waiting in the queue and what was published (2026-07-29, predecessor). The simplest
  design: the app need not care past "accepted", can show the relays routing chose and whether (at
  first also when) it published to them (2026-08-17, predecessor); the three app uses are: accepted
  and forgotten, "published!", and "published to x relays" updating live (2026-08-17, predecessor).
  Apps show exactly what the relay answered, OK true and OK false, accepted or not, with no answer
  time (2026-08-17, predecessor). A "sent" state is "kinda worthless" (2026-08-17, predecessor); the
  user asked whether a write that was evicted would be "no found" when looked up (2026-08-17,
  predecessor). Knowing that signing is failing is in fava-signer.
- The user rejected adding an `intended` boolean to a relay entry and rejected id-only
  `Intended`/`Observed` reports:

  > 1. is RelayFact really needed? the intended bool is kinda redundant; if it's in the EventRecord as a relay and has a observed_at of null, then obviously that means it is inteded to be published, isn't it?
  > 2. this `Report` thing is kind of a clusterfuck imo:
  > * Intended -> not needed, just call passing the event, the relay and observed_at: null, when it is accepted call again with observed_at: now()
  > * Observed -> why? the publisher does have the event, so it doesn't need to just send the id, otherwise, for example, if this is the first time the event is stored by the cache and all we're giving it is the id then the event cache won't have the event to keep it even though it knows the event is in some relay and that the event should be stored! absurd!

  2026-10-12, current conversation. Relay updates carry the complete event, relay and optional
  observation time; absence means intended and a time records acceptance. This is not approval of
  a separate `Report` API or of an id-only update path.

  The 2026-10-23 answer below changes this for the event cache: intended relays no longer reach it
  (the "observed_at: null means intended" reading is replaced), and no time is kept.
- The event cache links an event to a relay only where it was published or seen, and
  fava-publications owns the intended relays (2026-10-23, Claude Code session
  `6f7b4939-1cfc-4c6b-9853-a082f046cdee`). Asked about keeping "intended" relays and observation
  times in the cache, at 19:57 UTC the user quoted the agent's "Dropping the times still leaves a
  per-relay "confirmed or only intended" flag." and answered:

  > … why? we should not persist the "inteded for relay x" on the cache; on the event cache we only associate event<>relay with where it was published ("EVENT" responds with OK=true) or seen (i.e. event returned on a REQ).
  >
  > fava-publications keeps its own list of "publication x is intended to go to relays x,y,z" and that's how an app can tell "to which relays will this publication be sent to?"
  >
  > I don't think there's much use to keeping "at what timestamp did we know relay x saw event y?"; not that I oppose keeping it, but it's not a requirement at all

  This changes the 2026-10-12 ruling above (an `observed_at` of null no longer means intended in the
  cache) and narrows the observations ruling that relay timestamps "might be useful for the event
  cache store to keep": the cache may drop times, and they are not required. The event record type
  is now `EventWithRelays` with only the relays that accepted or showed the event; the illustrative
  `EventWithRelay { event, relay, seen_at }` of 2026-10-22 (Product) was an example, and this
  answer defines confirmed relay associations. The 2026-11-09 approval below adds separate
  temporary intended associations in the shared cache; observation times remain unnecessary.
- On 2026-11-09, Codex session `01a1bfc8-1d8c-7c52-add0-189d074b9429` (exact UTC message
  times unavailable), the user asked to restore optimistic visibility for reads restricted to
  the publication's intended relays:

  > give me sensible proposal(s) to make this work properly, without hacks, and in a pragmatic way, not by adding a ton of machinery

  > I mean the obvious thing is tht we want the event cache to know that the event WILL be published to relayA while that's is still something that we want to do. I.e. the event cache would need to mark in some way similar to how we associate 'event id x was seen on relay x' but that means 'event id x will be sent to relay x' ? something like that.

  > perhaps it could be as simple as having an extra column in the event_id<>relay association table that has `seen_at: timestamp` or `seen:bool` or `pending:bool` or perhaps a different table altogether for intended destinations; not sure. we also need to be sure that new routes are added into this associqtion mechanism as they stream in from the router when routing a publication

  An agent proposed separate intended-relay associations in the shared event cache's memory,
  with fava-publications still owning the plans and supplying updates as routing and delivery
  change them. The user approved:

  > sounds good; let's do it at the event store shared cache in memory

  This changes the 2026-10-23 confirmation-only exclusive-read decision (fava-scope below).
  The column names, timestamp and table examples are illustrative; no physical storage schema
  was selected. Confirmed associations remain distinct from current publishing intentions.
- A rejected answer is a rejection with the relay's reason, not "waiting" or "stopped" (2026-09-10);
  `restricted:` is a rejection with a different reason (see Authentication). An agent proposed
  treating a rejection as permanent; the user agreed (2026-07-29, predecessor).
- Nothing is attempted forever, not even seemingly temporary failures, and even a relay offline
  "shouldn't be attempted forver" (2026-07-29, predecessor); an agent proposed that a relay that
  keeps failing is eventually given up on and that relays are not hammered the instant the app
  reopens; the user agreed to both ("yes, give up after a while", "yes, obviously", 2026-08-18,
  predecessor). Earlier an agent pushed back that deleting finished writes needs a relay that stays
  offline to count as given up eventually; the user agreed, and made that give-up a follow-up rather
  than part of that effort (2026-08-15, predecessor). Idea, not settled: a write waiting for an
  unreachable relay becomes "kinda done", counting as done without it (2026-08-15, predecessor).
  Apps need no visibility into backing off (2026-08-17, predecessor). For fava2: a send the relay
  never answered stays pending, "whatever is the prior state" (2026-09-10); a write lost with the
  connection is sent again when the relay reconnects (see Relays). When to give up is open.
- When a publication counts as "published": a default ("published to 2 relays or 100% of relays
  ...") and an app-supplied `done_when` (2026-09-07 10:09, "We don't need to overengineer this"); a
  routed publication is not done until the routers have a finished result (2026-09-07 10:32, see
  fava-routing). Earlier, routed and published are different facts ("it's done in terms of routing",
  2026-07-28, predecessor). Decided. How routers report "finished", and the exact `done_when` shape,
  are open.
- Per-relay states: an agent proposed Pending, Attempting, Accepted, Rejected, Failed, Unknown,
  Cancelled; the user agreed except "Unknown shouldn't be a state" (2026-09-01, predecessor);
  "Retryable is not a state, it's the lack of finality" (2026-09-01, predecessor); the name should
  be plain, like `PublishingStatus` (2026-09-01, predecessor). For fava2 the user rejected the name
  `MaterializationState` ("it means an event is signed") and stored "Stopped" records for
  non-existent consumers (2026-09-10); an agent then proposed a publication with its event, an error
  if signing failed and one delivery per relay (waiting, accepted, refused with reason), and the
  user answered with a proposal command (2026-09-10). The 2026-09-10 statements change the
  2026-09-01 list: a relay has answered (accepted or refused, with its reason) or not. Types and
  states must "earn their keep" (2026-08-12, predecessor). An OK true means the relay accepted the
  event (2026-08-12, predecessor).
- AUTH while publishing is decided by the app's policy (see Authentication).
- While waiting for a signer the event carries a placeholder signature; idea, not settled: the user
  would rather it were null, "" or "signature-pending" than zeros (2026-08-12, predecessor); on
  2026-09-15 called the value before its signature an ordinary event that "just has an empty sig
  field" (see fava-events). Open.
- An agent asked to confirm that publishing fixes `created_at` so an unsigned event keeps its id;
  the user agreed (2026-09-10). An event written offline on Monday keeps Monday's `created_at`
  (2026-08-18, predecessor).
- On 2026-10-01 the user directed publishing to delegate payload construction and signing:
  "err on the side of deleting checks"; the event builder owns the payload, selecting `.pubkey`
  is fine, "whoever calculates the event id thats it, we don't need to recalculate to check it,
  nor manipulate tags or shit". The publisher asks a signer for the payload's signature and
  continues when it arrives, without extra checks across boundaries it does not own.
- An agent proposed that each signing, acceptance, routing or delivery completion advances that
  publication, with one startup enumeration of unfinished work and no generic scheduler. The user
  answered "ok, not sure what you mean but ok" (2026-10-01).
- The user floated separate Tokio channels for publication notifications (2026-10-01), saying
  "I have no idea if this makes any sense at all or is rust idiomatic". The settled direction is
  simplicity: "how this is designed is completely up for grabs and should be as simple as possible;
  all complexity should be justified". Channels, broadcast payloads and API syntax are examples,
  not selected contracts.
- An agent proposed removing the publication-specific routing description that copies the event
  and the separately stored author that duplicates the event's author, passing existing event
  information through one routing contract. The user answered "yes, that sounds like it should
  be completely simplified" (2026-10-01).
- Asked to implement that publication-to-router simplification, the user said "send a subagent
  to do it and land it and tell me which one is next" (2026-10-06, current Codex conversation;
  exact UTC time and session attribution unavailable).
- An agent asked whether a publication's wait should end once the owner stops, and whether to merge
  a branch; the user answered "Yes. Merge." (2026-09-11), and the agent took it as approval. The
  next day the user asked what "reports the owner stopping" means (2026-09-12).
- Cancelling a publish is KISS: stop sending to new relays and drop unfulfilled demands, nothing
  special (2026-09-12); there is no cancel after an event was sent (2026-09-01, predecessor). A
  "Cancelled" state is an idea (see Authentication).
- An app retries a relay by publishing the signed event again; no retry of the same intent
  (2026-08-18, predecessor). Publishing the same event twice, even to one relay, giving two receipts
  "is completely fine" and needs no special machinery (2026-09-10). No app-provided ids and no
  pagination (2026-08-17, predecessor). A dedup rule treating a rewritten message as the same write
  is "a completely YAGNI totally hallucinated fucking requirement" (2026-08-17, predecessor).
- Tagging is a builder primitive: `a`, `e` and `p` tagging and relay hints are not each app's job
  (2026-07-29, predecessor); consumers tag with a target (`.tag(event)`, `.tag(author)`), with relay
  hints, `p` after an event, `a`+`e`+`p` for replaceable events, NIP-22 tagging, so tagging an
  event, an author or an article applies proper tags and consumers do not tag with raw rows
  (2026-09-04; an agent confirmed where this was said earlier and the user agreed). Reply and repost
  builders: a NIP-10 reply for kind 1 and NIP-22 otherwise; a kind-6 or kind-16 repost (2026-09-04).
- Builders, delivery relays on a builder, minimum validation and higher-level builders are in
  Protocols (see Protocols).
- Editing replaceable events: first, offline edits of any replaceable event are kept as edits and
  re-applied on a newer version found later, for every replaceable kind, not only kind 3, kind 3
  being "JUST AS AN EXAMPLE" (2026-08-12, 2026-08-14, predecessor). Then "kill the semantic
  operation shit; it's way too soon" (2026-08-19, predecessor), and later that day "I still want all
  the stuff ... delta based publishing" (2026-08-19, predecessor), with protocol crates'
  follow/bookmark/relay-list edits built on delta primitives (2026-08-19, predecessor); edits that
  find a newer event on a relay re-apply and publish again to the intended relays (2026-09-03,
  predecessor). For fava2: design so it can happen later, but not "out of the gate": "construct the
  event change on top of the best-known version at the time of publishing and hope for the best"
  (2026-09-04). The last holds. Lossless list-edit conflicts are out of scope (2026-09-07).

The user corrected the publication-storage and fava-scope proposals, and approved observing invalid
events through Relay. The adapter owns persistence details; deletion and periodic GC are candidate
mechanisms, not a selected algorithm. For publication, an exclusive set replaces explicit and
routed destinations. The exact message follows:

> > Persist unfinished publications only
>
> this should be up to the adapter that's used to persist this kind of stuff. fava-publications shouldn't know/care about what's the algorithm/storage that keeps this information. We should, initially, have a simple fava-publications-store-json that saves a $app-provided-path/<publication-id>.json with the status -- when something is terminated we can either delete or do some type of period GC on those files or something -- KISS, we dont need something super complex, we just need to ensure that a storage concern/details doesn't muddy the waters of the fava-publications crate (or whatever that existing crate is called)
>
> > Let Scope compute publication relay selection
>
> Yes, good catch; exceptions/leakage or almost always signs that something wasn't properly done.
>
> That said, the example for on_relays/exclusive_relays for the publication flow doesn't make sense: if I do something like `fava.scope( on_relays = { A, B }, exclusive_relays = { B, C }).publish(event)` we should just ignore on_relays and publish to what's on exclusive_relays. Meaning, if the publish has on_relays and no exclusive_relays, we publish to  on_relays and to wherever the routers say. If we have exclusive_relays we dont ask for any routes from the routers and exclusively publish to wherever exclusive_relays says, regardless of what on_relays says.
>
> makes sense? lets make sure this is $cohesive -- if I'm getting something wrong let me know, don't just blindly comply.
>
> > Observe forged-event totals through Relay
>
> yes, $simplify this -- makes sense. Dont' say it as "forged", the term should be invalid_events()

2026-10-07, current Codex conversation; exact UTC time and session attribution unavailable.

The user then replaced the earlier routing flag and relay-set normalization rules for reads and
writes:

> Make on_relays additive for reads and writes consistently, no `routing` parameter should exist, instead `exclusive_relays` means "no routing". So on_relays means "do the thing on these relays + whatever the routers say" and exclusive_relays means "do the thing on these relays and don't even query the routers". Mixing both on_relays and exclusive_relays means, for reading "query in the exclusive_relays, but if something comes attributed to one of the relays in on_relays (whether from the cache or from some other subscription), accept it", for publishing on_relays is basically ignored if there's an exclusive_relays set

> Exclusive relays win; remove the rejection (Recommended)

2026-10-07, current Codex conversation; exact UTC time and session attribution unavailable.
The mixing rule for reading was changed on 2026-10-28: an exclusive set clears on-relays (see
fava-scope).

- An admission/restoration "three cases" split and a `Body`/`Body::Unsigned` type, proposed in an
  unmerged draft, are rejected as overcomplex: "why is there even a `Body` type or a `Body::Unsigned`
  type at all???! It's idiotic; this is just a fucking event with or without signature. That's it!"
  (2026-10-10 09:31 UTC, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2`). The user gave the wanted
  shape directly: fava.publish(...) requests publishing; the adapter saves whatever event it was
  given, signed or not, and returns the publication id; as a signature or routing result arrives it
  is persisted; on a crash before that persist, the app restarts and sees the unpublished event
  missing whatever did not get written (signature, or routes) and "it will simply resume the
  publication process from where it was left off (i.e. needs to get the signature, or routing, or
  whatever)". The user asked for restart to resume from wherever a publication was left, plainly,
  with no case-split type added on top of it.
- Drop-triggered delivery teardown (2026-12-03 10:38 UTC, Antigravity session
  `bd09f2b9-fa71-49fb-9960-3656d021cba5`): an agent noted that tearing down
  `fava-publications`'s detached delivery tasks when `Fava` drops was still outside the routing
  teardown work and offered to track it; the user agreed ("yes").
- Release signers once the signature is obtained (2026-12-06): responding to an ephemeral-signer
  retention report, the user ruled that once a signature is obtained `fava-publications` should not
  retain the signer anymore ("like I think how ndk and rust-nostr do it would make more sense; a
  signature is gotten, then, once we have the signature we shouldn't need the signer at all anymore;
  if there's a need to nip42 auth to the relay that would be a concern of the codepath that deals
  with nip42") and confirmed accepting the trade-off that publication progress does not report
  per-relay waiting reasons such as waiting on relay connection or waiting on authentication for
  now ("that's an ok trade off until we need it if it simplifies things").

## fava-routing

- The library, not the app, deals with relay hints in NIP-19 references (`nevent1`, `naddr1`,
  `npub1`, `nprofile1`) and with outbox when fetching what they name; an `naddr1` without relay
  hints can be found through its author's kind 10002 on the indexers (2026-07-12, in NMP, said while
  designing content rendering, the first as a question).
- By default a publication goes out per outbox; app relays are always read from and published to
  (2026-08-17). App relays are used when no explicit relay is given (2026-08-17).
- The user also said "indexers: always publish kind:0, kind:3, kind:1xxxx events in them"
  (2026-08-17, in NMP). No later statement of the user's changes it.
- Publishing to a specific relay has many uses besides groups: an app's "publish to this relay"
  input, a wiki crate using the user's wiki relays, a DM crate using DM relays. An app says "publish
  this event" and gets outbox by default; a protocol crate supplies its own relays; or the app gives
  exact relays (2026-07-28; again 2026-09-06). Ideally the app only says "figure it out how to route
  whatever I'm publishing" or "use these exact relays" (2026-07-28).
- Idea, not settled: routing might just turn a queued "Auto" item into an "Explicit" one
  (2026-07-28).
- Whether an outbox route has everything it will get is knowable: EOSE from the indexers tells
  whether a pubkey has a kind 10002 ("an outbox can end too", "very knowable", 2026-07-28). Once the
  relays for the author, the app relays and the recipients that have a relay list are known, the
  outbox item is consumed (2026-07-28). An agent recommended that a single discovered relay not
  finish a routed publication early; the user agreed: a publication is not "done publishing" until
  the routers have a finished result, for the outbox router an EOSE for the recipients' kind 10002
  (2026-09-07).
- A routing crate uses the ordinary querying system to fetch what it needs, never a parallel one
  (2026-07-28). fava-routing engines that query relays differently from apps are "an immediate tell of a
  bad design" (2026-09-03).
- Idea, not settled: a "what will this compute to" preview of the relays a DM would use, so an app
  can disable sending when a party's relay is unknown; the preview could be one-shot, with an
  observable variant possible (2026-07-28, for a NIP-17 crate).
- Publishing does not wait for routing to finish: known relays (app relay, own write relays,
  recipients' known read relays, the relay where a replied-to event was found) get the event at
  once, and an unknown recipient's relays are added when they are found, a relay learned later (for
  example after the indexer answers) being published to when it arrives (2026-08-11 question;
  2026-08-18 and 2026-09-03 scenarios). fava-routing results come in stages and are streamed in
  (2026-09-03, 2026-09-09).
- On 2026-10-06 the user restated this for both reads and writes:

  > routers might sometimes be able to tell immediately the routing, sometimes with a lot of latency; results need to be able to be provided as they arrive without waiting for one set completion -- both for read/writes
  >
  > for example, if I publish an event p-tagging alice and bob it would need to be published to a subset of my write relays and alice and bob's read relays, maybe the outbox router has in an in-memory LRU my own write relays, so it can tell that immediately. alice's relay list is not in memory but it's in the cache, so when it queries fava-subscriptions for kinds:[10002], authors:[alice,bob] the 10002 of alice comes immediately served from the cache, so it coems quickly. Bob we don't have so maybe it needs to REQ on the outbox-configured relays, so it will be far slower than the other two.
  >
  > Just because receiving the 10002 of bob is slow doesn't mean we need to hold up the publishing to my write relays or the selected alice's read relays

  Current Codex conversation; exact UTC time and session attribution unavailable. The cache
  arrangement is an example; the requirement is that slower discoveries do not hold up using
  destinations already found.
- The user authorized replacing separate router destinations/completion reads with one
  observation, removing fava-router-outbox's stored completion flag while preserving incremental reads
  and writes: "do it." (2026-10-06, current Codex conversation; exact UTC time and session
  attribution unavailable).
- Not publishing a reply to the relay where the parent event was read is a bug (2026-08-11).
- Not every relay in a list is used: a publication is never sent to all the relays a recipient's
  kind 10002 lists, so apps are not easily DoSed (2026-08-11, in NMP). Idea, not settled, from the
  same message: at most two relays per tagged pubkey, preferring connected ones; the user called
  this complex and not critical and left it to the agent. Reads compute the fewest relays covering
  the authors, ideally two per author, never all of an author's 500 relays (2026-08-19). Which relay
  to ask depends only on the filter's authors, not on splitting addressable events (2026-08-19).
- The user selected:

  > 5. configurable, but we default to all author's write relays. the outbox router should take somethine like an optional author_max_write_relays: x. When set we choose that number of relays from the author's write relay candidates. Ideally (but we dont need to do this now if its not easy, we can just record that we want to do it at some point), it will choose from the write relays that we are connected to already.

  2026-10-14, current Codex conversation; exact UTC time and session attribution unavailable.
- Naming: no NIP numbers in app-facing names ("routing = outbox(indexerRelays)"); the outbox crate
  is better named after outbox than NIP-65 (2026-08-12). An agent asked whether to use the user's
  words "outbox", "app relays" and "hints"; the user agreed: favour Nostr vocabulary (2026-09-03).
  "outbox" is taken by the outbox router, so the unpublished queue is not called that (2026-09-07).
- Local and private relay addresses, in order: answering a review item whose wording is lost, the
  user said "#9 needs addressing, localhost, 192.168, tor-relays, relays like nostr.wine/$npub"
  (2026-07-12, in NMP); then asked that every discovered relay be checked for who named it, e.g. a
  `ws://localhost` hint (2026-08-12); then said it is not a security issue, only "don't make the
  user try to publish to ws://localhost because someone left a stupid relay hint" (2026-08-12);
  called the provenance design YAGNI (2026-08-12); and floated never connecting to local addresses
  unless the app, an indexer or the user's own lists name them (2026-08-12, an idea). On 2026-09-24
  the user decided: "I don't want to filter out 127.0.0.1 relays -- at least not now". That holds
  now.
- Idea, not settled: when a recipient's chosen relay is unreachable, try another of their relays and
  give up after a retry (2026-08-15, NMP whiteboarding).
- Explicit relays and routing: "if there's no `relay` attribute then it's Auto" (2026-08-17).
  Made-up routing categories ("public", "AuthorOutboxes", "Demand::outboxes", "Demand::open") must
  not exist (2026-08-17). Separate read- and write-routing types are in fava-scope.
- Explicit relays and routing, change of direction: first "routing is always skipped if the
  read/write is done with an explicit list of relays" (2026-09-03) and "routing is always automatic
  *unless* the app specifies relays explicitly" (2026-09-06). On 2026-09-17 the user changed this:
  `sources.routing` says whether routers add relays; setting relays (`on_relays`) or exclusive
  relays defaults it to false; relays plus `routing: true` publishes to those relays "and in
  whatever else the routers say". The later statement holds. Which combinations fail is in fava-scope.
- The routers: an outbox router, a relay hint router and an app relay router; the outbox router gets
  the indexer relays (2026-09-03, also at construction, 2026-09-03); the app relay router's relays
  are always included (2026-09-03). The list was an example, not exhaustive (2026-09-03).
- Routers are installed when fava is built (see fava).

> I think my idea was to have it publish/req to relays following relay hints of an event we are tagging or loading stuff from. for example REQ "#e":[<some-id>] would mean: 1. load event some-id from the event-store; if not found: no route added by hints router 2. if some-id event is found in the event-store: return route hints of the relays where we've seen that event coming from. if we receive on the router a "publish event x" and the event payload has a [ "e", <event-id>, <marker>, <route-hint> ] the router returns <route-hint> as a target of where we should publish the event.

> keep the original lookup; this router is very simple and should add no annoyance

2026-10-09, current Codex conversation; exact UTC time and session attribution unavailable.

- Routers reusing underlying machinery without routing, clarification and change of direction:
  first, the user rejected a parallel lookup trait or router-only query API ("RouterQueries",
  "Lookups") (2026-08-23, 2026-09-04, 2026-09-10) and asked "why can't any router just do
  fava.subscribe()" (2026-09-10) rather than talking to `fava-events` directly, and if needed
  "just change how its fucking built" (2026-09-14). On 2026-12-03 (09:50 UTC, Antigravity
  session `bd09f2b9-fa71-49fb-9960-3656d021cba5`), the user clarified that routers should never
  route through other routers and that the goal was reusing the existing underlying machinery:

  > yeah, I think routers shouldnt need to ever use other routes; what I wanted was for routers to not need to reimplement access to cache, live subscriptions, talking to relays; all the underlying machinery that comes from fava-events,observations,subscriptions,cache etc etc

  On 2026-12-03 (10:06 UTC, same session), when an agent presented options to break the
  `Fava`–router ownership cycle, the user selected Option B: keep `RouterContext` and
  `PreparedRouter` in `fava` (zero new crates) with a strict bottom-up runtime DAG instead of
  `WeakFava`. What holds now: routers never invoke routing and receive `RouterContext` (exposing
  `fava-events`, `fava-observations`, `fava-relay-pools`, the live session, and `fava`'s
  `SubscribeBuilder` with routing disabled) rather than `&Fava` (routing A39, fava A58).
- fava-routing fragments a request: a filter for alice and bob may go to relay1 for alice and relay2 for
  bob (2026-09-09, 2026-09-10); routers choose a few relays, not all of each author's (2026-09-09).
- fava-router-fallback, change of direction: the user floated marking a fallback router, composing routers, or a
  `fallbackRelays` option (2026-09-09, ideas). On 2026-09-10 the user proposed, as a question
  ("something like that?"), that routers run in order, each synchronously returning what it knows
  given the routes before it and signalling additions later, with "fallback wouldn't be a special
  case, it would just be the last router"; later that day the user stated it: "Fallback" is not a
  special exception, "it's just he last router". The later statement holds. While a request is
  unchanged its relays only grow: a fallback REQ is not closed when an author's own relays or a
  better route are found later (2026-09-09). An agent asked about a route that only grows; the user
  agreed: "route only grows, yes, that's fine" (2026-09-10).
- No difference between reads and writes in router criteria (2026-09-10). Relay selection algorithms
  are router-specific: the outbox router picks from intersections, ideally two relays per pubkey
  (2026-09-10); ranking relays is for the future (see Relays). Routers receive the filter and the
  event as they are (2026-09-10).
- Idea, not settled: routing entries could carry "covers": the pubkeys a relay covers, or none, e.g.
  an app relay that covers no one but is included anyway; "people" is the wrong word, they are
  pubkeys (2026-09-10).
- Router reasons: first, the router declares a reason that can be compiled in or out, e.g. source
  "outbox", reason "pubkey x tagged" (2026-09-10 09:29); then a string, no legacy code, no router id
  (2026-09-10 09:40); then: router names are not hardcoded anywhere, no special forks based on which
  router is active, and ideally a simple runtime-only view of why a relay was used, not persisted,
  "very cherry-on-top" (2026-09-10 10:31). The last holds.
- fava-router-outbox memory, change of direction: the user asked whether queries could accept results checked
  within some time (2026-08-23 and 2026-09-03, earlier repositories; again 2026-09-10); when an
  agent proposed reusing an indexer's completion of the exact same filter, the user said a query
  already run that contains the new one should count, "Should be if a query was contained. No need
  for exact", e.g. kinds 0 authors [1, 2] covers kinds 0 authors [1] (2026-08-24), and floated a
  scope option like `LastChecked(3600)`, "hit relays from that list if we haven't checked them for
  this in the past hour" (2026-09-07), noting the memory cost and that the outbox router needs this
  for kind 10002 (2026-09-07); the name "freshness" was rejected (2026-09-07). An agent proposed
  keeping recent checks within a memory budget; the user agreed and asked whether to use an existing
  LRU crate rather than writing one (2026-09-07). Idea, not settled: the outbox router could keep a
  cache-only, relay-free subscription to kind 10002 so any new relay list updates its LRU
  (2026-09-10). Size: "LRU 1000 entries", answering an agent's question on its size (2026-09-10). On
  2026-09-12 the user decided: "KISS. No support for it at the primitive level. Only outbox router
  locally supports this in some in-memory state"; "We might revisit this decision later". On
  2026-09-13: the outbox memory is an LRU map of pubkey to relays, recording an empty result for a
  pubkey whose lookup ended with EOSE and nothing, so kind 10002 is not fetched again, "not even
  from the cache". The 2026-09-13 detail, the outbox router's own map, holds now. The 2026-09-12
  "no support for it at the primitive level" is changed by the user's 2026-10-28 and 2026-10-29
  statements: a subscription can accept a recent relay check (see fava-subscriptions).
- fava-router-outbox consumes the selected event data; it does not choose the replacement winner:
  "yes, outbox router shouldn't be doing that check; wherever that check belongs, it definitely
  doesn't belong in a consumer, and outbox router is just consuming that data" (2026-10-06,
  current Codex conversation).
- Keep the generic replacement-owner question tracked while focusing the current work:
  "let's stay focused on the subscription/outbox thing but track the '**where should generic
  event-replacement rules live**' questions wherever we're tracking all these things so we don't
  lose sight of it" (2026-10-06, current Codex conversation).
- Noticing what a subscription just received, which the outbox router needs, is a normal part of
  every subscription, not bookkeeping in the router (see fava-subscriptions).
- An agent asked the user to confirm that a changed request gets a fresh route and REQs it no longer
  needs are closed; the user agreed (2026-09-10).
- An audit said replies and reactions are not routed to the author's read relay; the user asked why
  individual events would have any routing exception (2026-09-24). An agent then recommended keeping
  routing of reads that name pubkeys only in tags parked; the user said "the filter gap on outbox is
  real and should be addressed" (2026-09-24).
- Runtime configuration of the app relays (2026-11-03, via the coordinating session; exact session and
  UTC message time unavailable). This changes the earlier statement that `AppRelays` is fixed
  (2026-11-02). The user asked:

  > can't we just add to AppRelays something like ... app_relays.relays() // read relays /
  > app_relays.add_relay("wss://....") // adds a relay / app_relays.remove_relay("....") // removes
  > one relay / app_relays.set_relays(relay_list) // replaces the relay list. I don't care about
  > how this behaves; i.e. if it takes effect retroactively ... ideally it does affect existing
  > subscriptions; at least add_relay() would, removing relays from existing subscriptions I don't
  > know if it's supported. But if retroactively affecting is complex in any way, then it doesnt
  > matter

  and, about holding the router:

  > but then the app needs to keep track of the app relays router? can't fava just give it the
  > handle in some way?

  An agent proposed the method names `add`, `remove`, `set` and `Fava::router::<R>()`; the user
  approved: "looks good -- implement, document, update readme(s) accordingly" (routing A11, A31).
  He then asked of the other routers:

  > the other routers should allow for runtime configuration too; do they?

  (routing A31).
- Router crate paths and type names (2026-11-03, via the coordinating session; exact session and
  UTC message time unavailable). The user said:

  > I wish the crates would be on crates/routers/{app,outbox,fallback} tbh and the name to be
  > fava::routers::{Outbox,App,Fallback}Router

  and then:

  > let's park that idea, for now let's just do crates/routers/<router> and fava::<router>Router

  The coordinating session told him `fava::OutboxRouter` is a dependency cycle (`fava-router-outbox`
  depends on `fava`) and asked how to handle it. He answered:

  > b

  meaning no re-export from `fava` for now; each router is imported from its own crate (routing
  A32).
- REPL router flags (2026-11-03, via the coordinating session; exact session and UTC message time
  unavailable). The user said:

  > let's make the repl have $<router>_router predefined for the routers installed. fava-repl
  > --routers app,outbox would install and define $app_router and $outbox_router or fava-repl
  > --app-router-relay relay1 --app-router-relay relay2 would install and define $app_router and
  > configure it with relay1,relay2 -- same command with --routers outbox would do exactly the
  > same but also install and define $outbox_router -- for example: fava-repl --routers fallback
  > --outbox-router-relay relay1 would install and define $outbox_router and configure it with
  > relay1 and install and define $fallback_router with [] later I could do
  > $fallback_router.add('relay2')

  (routing A33).
- REPL configuration, `setup!` and the environment (2026-11-03, via the coordinating session; exact
  session and UTC message time unavailable). The user said:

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

  (e2e A98).
- REPL init file (2026-11-03, via the coordinating session; exact session and UTC message time
  unavailable). The user said, on the config holding REPL lines:

  > let's add some way to run some arbitrary repl when the repl starts; that way we'll load the
  > session signer

  then:

  > this is a really good idea and you know wht it's starting to sound like to me? like we might
  > be able to not define $fava at all hardcoded. we could literally just ship with a default
  > init.fava that configures $fava like [... $fava = FavaBuilder::new()...., $limit = 50,
  > $filter1 = { kinds: [1], ..., $fava.log_in($alice)]

  and, on the flags:

  > I'm fine with killing the flags

  and, earlier, on his default config:

  > make my default config have relay.primal.net as app relay and purplepag.es as outbox and
  > in-memory cache

  and, on the init file's echo (2026-11-03, via the coordinating session; exact session and UTC
  message time unavailable):

  > I don't want the commands to be seen nor their output

  (e2e A100).
- Publication recipient `p`-tag limit and list exclusion, change of direction: on 2026-07-11
  (07:27 UTC, Claude Code session `fc712473-8d8b-4d5f-86cd-61b78dbc8b41`, in NMP), the user first
  said that a publication also goes to `p`-tagged users' read relays, except for kind 3, kind
  `1xxxx`, or events with more than 10 `p` tags:

  > … I also mentioned only `authors` but the same concept is for `p` tags -- i.e. if the user publishes an event p-tagging a user we need to publish AS WELL in the relay they expect in their 10002 (to a limit, if an event has more than 10 p-tags or if the event is a kind:3 or kind:1xxxx we don't publish in their inbox relays)

  On 2026-12-03 (09:08 UTC, Antigravity session `bd09f2b9-fa71-49fb-9960-3656d021cba5`), the user
  reaffirmed excluding kind 3 and list events (`10xxx`) regardless of `p`-tag count and changed
  the non-list threshold from more than 10 to 5 or more:

  > when there are many p-tags in an event it shouldn't be delivered to their p-tagged recipients; and kind:3 nor any kind of list (10xxx) should either regardless of the number of p-tags. For non-list we should have a limit of maybe 5 p-tags -- if >= 5 p-tags we dont route to the p-tagged people.

  The later statement holds: kind 3 and list events are never routed to `p`-tagged recipients
  regardless of `p`-tag count, and non-list events with 5 or more `p` tags (`>= 5`) do not route
  to `p`-tagged recipients (routing A36–A38).

## fava-scope

- On 2026-10-17 10:53 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`, the
  user removed the store-read bypass while requiring a way to ask the relay for current data
  regardless of cached matches. This replaces earlier `cache: false` read semantics; disabling
  relay demand remains a separate choice. Changed on 2026-11-02 (below): a read can skip the
  cache again, as `skip_cache()`.

- A set of relays is a plain collection, not a type of its own: "a simple array should be used"
  (2026-08-17, earlier repository). Restated for fava2: "relays should just be relay urls always"
  (2026-09-17), and a relay "policy" must stay simple, since "we already have a type for relays"
  (2026-09-17; the user's words "it should invent a new type" are read, from the sentence around
  them, as "should not").
- Explicit relays and routing, and how that changed on 2026-09-17, are in fava-routing (see fava-routing).
- No separate read-relay and write-relay types: an agent said separate read-routing and
  write-routing types go away if "empty means route it", and the user agreed (2026-08-17, earlier
  repository); "separating "ReadRelay" and "WriteRelay" as a type is kinda strange" (2026-09-06); a
  `WriteRelays` symbol has "no fucking reason" to exist (2026-09-17).
- How the account and relays are named changed. First: relays and signer passed with the publish
  call (`publish(event, relays?, signer?)`, 2026-08-17, earlier repository); then the user proposed
  `.with_account(pubkey)` for both publishing and querying, and an agent proposed dropping `.by()`
  and `.authenticated_as()` for it; the user agreed, and there is no `Query::with_relay_access` at
  all, "that was the point of with_account" (2026-08-30, earlier repository); "Eliminate ALL other
  ways of specifying an account other than fava.with_account(bob). Not specifying it means it uses
  the current logged in account" (2026-09-03, earlier repository); relays named on the builder or
  query, `builder.with_relays([...])` (2026-09-06). Then, on 2026-09-07, the user proposed
  `fava.scoped({ .... }).query(....)` "because all combinations are valid", used for reads and for
  `publish`. On 2026-09-10 the user asked for "a single $cohesive verb" that every operation
  receives: `fava.scoped({ with_account, use_cache, use_relays, relays })`. The single `scoped` verb
  holds now for relays: on 2026-09-17 `.scoped()` became "the only way of doing this kind of thing"
  (reversed for identity on 2026-11-02, see Shorthands below); its fields
  were changed on 2026-09-17 (the shape below), and "all combinations are valid" was changed on
  2026-09-17, when invalid combinations were made to fail.
- A scope carries: cache use, whether to hit relays, which relays to read and write, whether results
  come exclusively from those relays, and the account "in case relays are/might need AUTH, or for
  publishing", and "I think the store should use this same scope, as well as fava-events,
  fava-publish" (2026-09-11). On reads the account is only for AUTH, with no `req_as`, and reads
  under different scoped accounts use one connection per relay URL until a connection authenticates
  (changed 2026-11-02, see Authentication).
- An agent listed that `cache: false` affects reads only and every event is still written to the
  cache; the user answered "10 no" and added that ephemeral events are never written to the cache
  (2026-09-11). Asked the same day whether replacements and deletions always reach the cache even
  with the cache off, the user answered "6 no". This was interpreted as a scope-controlled
  write exclusion.
- The user later corrected that interpretation directly:

  > that's wrong, publications cache:off means nothing, cache:off just means "don't read from the cache" -- if an event is correctly published to a relay, even with cache:off in the scope, the event should be added to the cache.
  >
  > in that example both an observer and the cache should have version 3 (once the event is published to a relay).

  2026-10-12, current conversation. This replaces the preceding write-exclusion interpretation:
  `cache` controls reading the cache, not whether a successful relay publication is cached.

> 3. I really dont care about what happens when saving publication progress... whatever is simpler/requires less code... it's such a stupid mundane detail I dont care one way or the other
> 4. per destination give-up. we give up on a destination when it has explicitly rejected the publishing (i.e. we were able to talk to the relay and the relay rejected the event), for relays we can't connect to we give up on that relay after a) the same publication worked on other relays (i.e. we were able to connect to other relays and publish to them) and we have attempted 20 times to publish to that relay. -- this should be a local concern anyway so we can refine the "give up on unreachable relays" later.

- An agent asked whether exclusive scopes also show the app's own events; the user answered "3 y"
  (2026-09-11). On 2026-09-30 the user narrowed this: "local events should only qualify if they
  want to publish in that relay when exclusive_relays is set". On 2026-10-23 at 20:14 UTC the user
  overturned that restriction (Claude Code session `6f7b4939-1cfc-4c6b-9853-a082f046cdee`). Asked
  whether an exclusive-scoped observation shows the app's own unpublished event by its intended
  relay, he chose to show it only once a relay sees it:

  > ok, fuck it, let's go with option i: show the post once the relay sees it; it'll only affect queries that ask for a specific relay so that's fine

  This overturned the 2026-09-30 entry above. It was itself changed by the 2026-11-09 approval
  under fava-publications: current intended-relay associations in the shared cache also qualify
  for exclusive reads, without claiming that a relay accepted or showed the event.
- In the same answers (2026-09-11) the user agreed ("y") that a publication with relays off is
  accepted locally and sent nowhere (item 4), that one relay set serves reading and writing (item
  5), and that odd scope combinations get meanings instead of errors (item 7). All three were
  changed later: separate `on_relays` and `exclusive_relays` (2026-09-17), invalid combinations fail
  at `scoped()` (2026-09-17), and a publish with no delivery path is an error (2026-09-18).
- The shape of the scope (2026-09-17): `fava.scoped({ account, sources: { exclusive_relays, relays,
  cache, routing } })`, with `exclusive_relays` "from what relays to accept events from or to
  publish to", the relay array "from what relays to add a demand/publish to", `cache` "query the
  cache?", `routing` "use the router to add relays?". The same day the user renamed the relay array
  to `on_relays` "to avoid the relays bool vs array"; `relays: false` means no relay work.
  `exclusive_relays` alone is valid and also supplies `on_relays`; both are given only "for the very
  very rare case where they are different". An agent explained that `cache: false` skips historical
  reads and still observes newly accepted events; the user answered "ok" (2026-09-17). An agent then
  recommended that `on_relays` be a subset of `exclusive_relays` when both are given, and the user
  told it to update the change; when the user asked whether the proposal deviated from what the user
  wanted, the agent withdrew the subset rule (2026-09-17).
- A scope with relay work off still observes (see fava-subscriptions). There is no "NetworkPolicy": "the
  scope is "use relays for this or not"" (2026-09-15), and an agent's report that the design still
  kept `NetworkPolicy`, `VisibilityPolicy` and fetch-stage machinery got "ok, fix it then"
  (2026-09-15).
- Idea, not settled: "if it's easy to implement", a no-cache query would not match queued events
  because the queue "is a store after all", and the setting might be named `from_stores`
  (2026-09-07); the name became `cache` (2026-09-17).
- Shorthands: an agent recommended fluent modifiers (`fava.account(bob).only(hosts)`) plus `scoped`,
  and the user asked for a proposal (2026-09-14); on 2026-09-15 the user said such shorthands are
  "just syntax sugar" equivalent to `fava.scoped({ only, account })`. Changed on 2026-09-17: "for
  now I want .scoped() to be the only way of doing this kind of thing. no only, via, account, etc".
  Idea, not settled: "we might add the syntax sugar later". For identity, this is reversed on
  2026-11-02 (below): who acts gets its own door; relays stay on `.scoped()`.
- On 2026-11-02 (Claude Code session; exact id and UTC time unavailable), after an agent leaned on
  the 2026-09-17 ".scoped() to be the only way … no only, via, account" to keep the account inside
  the scope, the user said:

  > I am pushing back on the "only scoped()" for identity and all that, so don't keep resurfacing it...

  This reverses the 2026-09-17 ruling for identity (who acts: a signer or a read-only key, logging
  in and out, switching, several accounts). The ruling still holds for relays.
- On 2026-11-02 (same session) the user proposed dropping scoped handles:

  > wht if we get rid of scoped() stuff and move the relay/cache settings stuff to be chained like
  >
  > fava.subscribe(...).use_cache(false).on_relays([relay1,relay2]).start()
  >
  > fava.publish(...).only_on_relays([relay1])

  An idea he floated as a question. `use_cache(false)` meets his 2026-10-17 removal of the
  cache-read choice (above); he has not said which holds.
- Asked to choose between `with_account` and `with_session` for the identity door, the user said
  (2026-11-02):

  > I really dislike "accounts"

- Asked whether `Fava::new` should stop taking signers, so logging in hands a signer to delivery
  and restored publications resume then, the user said (2026-11-02):

  > yes, fava::new should stop taking signers

- On how fava-follows reads (2026-11-02):

  > about fava-follows: follows shouldn't have its own relay settings

- Asked what `use_cache(false)` meant against the 2026-10-17 removal (above), the user said
  (2026-11-02):

  > use_cache(false) means it bypasses the cache, as-in, it doesn't read from the cache at all. I guess we could call it skip_cache() instead.

  This changes the 2026-10-17 removal for reads: a read may skip the cache.
- Asked whether to keep app-wide relay defaults (his 2026-09-17 "fava.default.use_relays =
  false" and `fava.apply(overrides)`, above), the user said (2026-11-02):

  > huh? I dont undetstand; there should be no "app-wide" relay defaults; that's the job of routers, particularly of app router that always returns the configured relays as the router to be used

  This changes the 2026-09-17 changeable defaults: there are none for relays.
- Asked whether the identity type should be called `Session`, the user said (2026-11-02):

  > Session, yeah, sue.
- One code path per operation, scoped or not. The user first said `FavaHandle` methods may only wrap
  `fava.subscribe`, `fava.publish` and the like, which carry the logic: "there CANNOT be ANY logic
  in FavaHandle::{subscribe,publish} that is NOT in fava.subscribe" (2026-09-15). On 2026-09-17 the
  user put it the other way: `fava.publish()` without `scoped()` "literally takes a FavaHandle with
  the default values", so `Fava`'s own methods are the handle's with the defaults, and operations do
  not care whether `scoped` was used. The later statement holds; in both, there is one path.
  `fava.watch` is sugar over subscribe (see fava-subscriptions). `query` does not get its own way
  to restrict sources, which would be a second way of saying the same thing: "isn't that what
  .scoped() is for?" (2026-09-15).
- Naming: an agent proposed a cloneable scoped handle called "View" and said the name was open; the
  user rejected "View" as "such a generic name", the agent recommended `FavaHandle`, and the user
  chose it (2026-09-14). The account in a scope names an account by its public key (see fava-signer).
- Changeable defaults (changed on 2026-11-02 for relays: "there should be no "app-wide" relay
  defaults", under fava-scope below): the user proposed treating the handle as "current configuration" the app can
  change (`fava.default.use_relays = false`, 2026-09-17), then asked whether it could be
  `fava.scoped({ .... }).apply()` or `fava.apply(fava.scoped(...))`. An agent recommended
  `fava.apply(overrides)` for future defaults and `fava.scoped(overrides)` for an independent
  handle; the user agreed (2026-09-17). No backwards compatibility for the removed selectors
  (2026-09-17).
- Changed on 2026-10-10, current conversation: remove the direct fava operation doors for now.
  "instead of calling fava.publish() or fava.query(), etc etc apps will always call
  fava.scoped(....).publish(). And we can have a fava.default() which returns the currently
  configured scope so apps can do fava.default().publish(...) -- this is just to simplify things
  for now; once things work ok we will add back some convenience methods." The settled direction
  is that an operation goes through an explicit scoped handle or `fava.default()`'s configured
  default handle. Only signatures beyond that direction and later conveniences remain open.
- Changed on 2026-11-02, current conversation: the user asked for the first of those conveniences.
  Later statement holds now; it changes the 2026-10-10 removal as to `subscribe` and `publish`:

  > can we have fava.subscribe() which equals fava.default().subscribe() and same for .publish() ?

  Only `subscribe` and `publish`; `query` and `sign` stay on the handle.
- Nested queries: an agent said a scope applies to the outer query while nested follow queries keep
  their own scopes, and the user agreed (2026-09-07). On 2026-09-10 the user wrote that the scope
  "applies to the two fava.queries inside the subscribe", for example to
  `fava_nip02::follows_for(bob)` inside a scoped subscribe; this later statement changes the earlier
  one and holds now; the same message allowed the scoped form to come "in a followup … whatever is
  simpler".
- Live relays, in order: the user asked what the downside would be of making `Live` omnipresent,
  with a `Live<Scope>` that never changes (2026-09-15, a question); floated a live list of relays in
  the scope, and even "the entire Fava handle itself is live" (2026-09-17 11:21 and 11:40); rejected
  an agent's exception where finite calls sample a live set: "No exceptions", "if a thing is still
  running, it reacts to changes in the live relays, if its not live, it doesnt" (2026-09-17 14:44);
  then removed live relays altogether: "let's remove capability of live changing relays and simple
  groups should just not support that either" (15:01), "no live relays can be specified" (15:06).
  The removal holds now: relay inputs are fixed.
- Any mix of exclusive relays and routing fails "at the scoped() call level" (2026-09-17). This
  changes the user's 2026-09-11 "7 y" that odd combinations get meanings instead of errors.
  Normalization keeps no history: "just normalize, the "history" is completely irrelevant"
  (2026-09-17).
- Publishing with `relays=false`, or with empty `on_relays` and routing off, errors immediately:
  "there's no point in saying .publish() when we have guarantee that the publication will never be
  sent anywhere" (2026-09-18). An agent had recommended keeping both as a local-only publication;
  this changes that earlier design and the user's own 2026-09-11 "4 y" that a publication with
  relays off is accepted locally and sent nowhere. Earlier the user had asked that an "explicitly
  empty relay set" with relay use on, or with `.publish()`, be "a failure, right?" (2026-09-07); for
  reads it is not settled.
- Whether `Fava` is one non-cloneable owner or stays cloneable beside `FavaHandle`: the user called
  it "an implementation detail" and asked for the agent's recommendation (2026-09-24). The agent
  recommended keeping `Fava` cloneable, as on master; the user agreed ("ok", 2026-09-24).
- Rough edges the e2e REPL exposes are feedback on fava's own API: "we are doing this exercise also
  to model what the fava crates dsl should look like; so whatever is unconfortable here is feedback
  to improve the fava crates" (2026-10-28, Claude Code session
  `db811207-3f40-4f03-ae87-698c2e5b1d16`). The user approved building a scope with methods,
  `Scope::new().account(bob).on_relays([relay1])`, in place of nested struct literals (same session).
- Exclusive relays clear on-relays (2026-10-28, Claude Code session
  `db811207-3f40-4f03-ae87-698c2e5b1d16`). Asked whether "only this relay" should keep needing
  `on_relays([]).exclusive_relays([relay])`, the user answered:

  > yes, exclusive_relays should clear on_relays, the "only ask relays A, B, C but also accept events from relays A, B, C, D" is YAGNI, we can drop that support

  This changes the 2026-10-07 mixing rule for reading ("if something comes attributed to one of
  the relays in on_relays … accept it", quoted under fava): a read with an exclusive set no longer
  also accepts events from on-relays. It also ends the 2026-09-17 case of giving both sets "for the
  very very rare case where they are different".
- Scope getters (2026-10-28, same session). Asked about `Scope` having no getters, so the e2e REPL
  kept its own copy of what a scope was given, the user answered:

  > add getters, clean the repl

- `Scope::root()` (2026-10-28, same session). Asked whether to add a constructor meaning "start from
  fava's built-in defaults, not the app's" instead of clearing field by field, the user answered:

  > ok, Scope::root() is good

- `Scope` method names (2026-10-28, same session). Asked whether the getters (`get_account()`) and
  builder setters (`account(..)`) should follow Rust naming (getters without `get_`, setters
  `with_`), the user answered:

  > yes, switch interfaces to whatever is rust-idiomatic

- On 2026-11-02 (Claude Code session; exact id and UTC time unavailable) the user asked:

  > I have the feeling we've mixed on scope two separate things "who are we acting as (alice or bob)" and "how to interact with relays/cache" -- is that right?

  An agent answered yes. The user then said:

  > give me a proposed DSL

## fava

- On 2026-10-17, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`, the user chose
  synchronous event input (10:45 UTC), described fava as assembling the event-flow owners
  (11:26), selected a required cache backend plus configurable memory LRU (12:48), and said
  "Implement the plan." (19:53). The selected event-flow direction removes the assembly forwarding
  queue; exact constructor and callback shapes belong in the specs as agent assumptions.

- The entry point does not grow into owning things. Said first of the engine in nmp and the first
  fava, which fava2 replaced: the user hates "the engine growing and growing in responsibilities",
  because moving responsibilities into separate modules or crates made bugs "immediately obvious"
  (2026-08-17); keeping something in the engine needs "a very bounded way of not getting state and
  responsiobilities intermigneld all over" (2026-08-17); god-objects, god-structs and god-crates are
  to be broken apart (2026-08-19); the design favours "thin composition" of interfaces with clear
  boundaries and state ownership (2026-08-19). For fava2: the `fava` crate is "an absolute terrible
  place to put all ownership" and would grow into "a massive god thing that manages everything"
  (2026-09-03), and must not orchestrate work (2026-09-10); "no single part of Fava can grow out of
  scope and derail things" (2026-09-04).
- The entry point knows no protocol (see Protocols).
- The app configures routing and storage when it builds fava, in app terms (AUTH policies at
  construction appear only in the 2026-09-07 sketch below): routing configured like
  `outbox(indexerRelays)` without leaking NIP names into app code (2026-08-12); the user asked
  whether a sketch like `Fava::at(path)` implies a single type of cache, and construction does not
  imply a single kind of storage (2026-09-03); construction sketched as `Fava::new().cache(..)` and
  `.cache(FavaSomeCacheAdapter())` (2026-09-03), as `.storage({ event_cache:
  Storage::EventCache::Sqlite.new(...) })` and `Fava::new(..).routers([..]).storage({ event_cache
  }).auth_policies([..])` (2026-09-07), then `.routers([..]).stores({ event_cache, unpublished_queue
  })` (2026-09-07 08:34); an agent agreed to `.routers(..)` and `.stores(..)` and to crate
  directories grouped by purpose (like `crates/routers/outbox/` or
  `crates/stores/event-cache-sqlite`), and the user settled both ("2/3. Perfect. We're in
  convergenace on that point", 2026-09-07 08:58). The sketches are pseudocode by the user's own
  words ("just wild ideas"); apart from the `.routers(..)` and `.stores(..)` grouping and the crate
  directories the user settled, the syntax is not settled.
- `fava` does not orchestrate work between owners or translate between them: "why is `fava`
  orchestrating work at all?" (2026-09-10); `fava.publish()` should simply call the publications
  crate (see fava-publications). A relay's operations belong to a relay, not to the `fava` crate
  (2026-09-10).
- Routers are installed at construction, like `Fava::new().routers([ router1, outbox, whatever ])`,
  with no separate install step (2026-09-07 sketch, 2026-09-10). How routers use fava is in fava-routing.
- Construction does all the setup (2026-11-04). The user asked why routers could not be built from
  their relays and listed at construction:

  > why cant I just fucking do let outbox = OutboxRouter::build([ "wss://relay1", "wss://relay2" ])
  > let app_relays = AppRelaysRouter::build([ .. ])
  >
  > let fava = Fava::builder(...).routers([ app_relays, outbox ]).

  and, of starting delivery:

  > explicit delivery startup = its correct that start_delivery would attempt restored and newly
  > created publications (tbh, I'm not sure what's the fucking difference between those two
  > things!) -- and yes, I'm saying to call that as one of the last steps of .build(), so
  > fava::builder would create fava, set things up like routers and whatnot, and then call
  > publications.start_delivery()... not sure why this is hard

  and asked whether the router list should be required like the other arguments:

  > so this aproach is superior? should the array of routers be also a required parameter in the
  > builder like store, cache ool?

  An agent proposed `Fava::new(store, cache, pool, [app_relays, outbox])`, with no separate root
  builder, the router list required (`[]` is a valid list) and delivery started last by the
  construction itself; the user agreed: "sounds good to me". The `Fava::builder(...).routers(..)`
  line is the user's sketch; `AppRelaysRouter` is the user's name for the app router. Recorded as
  fava A49 and routing A34.

- Builder consistency across `fava`, `fava-subscriptions`, `fava-relay`, `fava-router-outbox`, and
  `fava-router-fallback` (2026-12-02, superseding A49's positional `Fava::new`). Reviewing the
  proposed 5th constructor argument for NIP-42 auth policies, the user asked:

  > can't we add a fava.start() to make assembling these things less chaotic instead of a 5th arg?

  and, on adopting the same builder pattern across other configured constructors:

  > I think this would make sense; it's the same pattern we have in other places, right? any other thing that should be made to adopt this pattern?

  Asked to confirm the terminal verb (`.build()?` vs `.start()?`) and whether to land the builder
  refactoring standalone before NIP-42 and lazy single-entity reads, the user answered:

  > 1. yes, build()
  > 2. yes, land this build stuff first completly unrelated to nip-42 or anything else

  Recorded as `fava` A56, `fava-relay` A65, and `swift-bindings` A33.
- Strict bottom-up runtime DAG with `RouterContext` and `AuthContext` in `fava` (2026-12-03,
  Antigravity session `bd09f2b9-fa71-49fb-9960-3656d021cba5`; see `fava-routing` above for the
  09:50 UTC verbatim clarification). At 10:06 UTC, answering an agent's options to break the
  `Fava`–router ownership cycle, the user selected Option B: keep `RouterContext` and
  `PreparedRouter` in `fava` (zero new crates), build owners strictly bottom-up with no `WeakFava`,
  and pass auth policies to `fava-relay-pools` at build time rather than via a post-build mutator
  (fava A58, routing A39, subscriptions A51, relays A66, authentication A1/A19).
- `Fava`'s own methods are the handle's with the default values, one path for both (see fava-scope).
  Since 2026-11-02 `fava.subscribe()` and `fava.publish()` exist and equal `fava.default().subscribe()`
  and `fava.default().publish()`; `fava.default()` is still the factory for everything else.
- Shutdown: the user never asked for anything about shutdown and does not care about it
  (2026-09-24). An agent had attributed to the user a design in which a non-cloneable `Fava` owns
  shutdown and shuts down when dropped; the user said it was not the user's. The agent recommended
  keeping master's shape (`Fava` cloneable) and dropping its proposed shutdown
  follow-ups; the user agreed (2026-09-24).
- On 2026-10-16 the user restated this:

  > fava "shutdown" support is completely out of scope; anything that talks about it, anything that
  > adds code to support it, anything like that is compeltely YAGNI; send a subagent to completely
  > remove it from everything: code, docs, plans, pads, anything that has special machinery to
  > "shutdown", "stop admitting", anything like that is YAGNI. When an app closes it'll stop writing
  > or close the connections to the relays because the OS closes the connections; we don't need any
  > special "shutdown" bullshit. `$simplify`

  2026-10-16, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2`.
- An agent called the `Fava::log_in` passthrough "a second door" beside fava-accounts and dropped the e2e
  REPL's log-in command that would use it; the user answered "remove the seocnd door, fine"
  (2026-09-24). The user did not say whether this also removes `Fava`'s other account passthroughs.
- On 2026-11-02 the user wished for a live current account that follows a switch of the logged-in
  account ("scope.current_account is a live query such that if I change the currently logged-in
  account it would use that account"); the full words are under Protocols.
- Set operations on a field and the account switch (Claude Code session
  `8e21731b-60c2-40e5-b578-f0480060d412`; times UTC). An agent proposed that a filter field take a
  list of parts whose set is their union, that `LiveQuery::combine` go away, and that a hold keep
  two paths from one input from showing different instants. The user answered on difference
  (2026-11-03 22:24:54Z):

  > I do want .without()

  He answered "1. yes, let's go with intersect() then" (2026-11-03 22:41:32Z) to the agent's
  question "Remove `combine`, keep it, or replace it with `.without()` plus `.intersect()`?", so he
  asked for `intersect`:

  > 1. yes, let's go with intersect() then

  He gave an example (an example, not settled syntax) of a list that mixes a live value and a
  pubkey written out (2026-11-03 22:20:39Z):

  > let sub1 = fava.subscribe({ kinds: [3], authors: [fava.current_pubkey(), pablo-pubkey] })

  On what the mutes subscription should do when the logged-in account switches from Alice to Bob
  (2026-11-03 22:41:32Z; the passage starts at his second bullet, after "we might have bob's
  kind:3 already in the event cache, so this time might be milliseconds to get, at least, the
  cached version."):

  > calculating the mutes' authors filter would know "current_pubkey() changed right now", which would trigger a recompute of the filter, but it could know that myFollows is a reactive subscription and that it's in state "recompiling" too (I'm making up that "recompiling" name, don't feel forced to use it) so instead of starting the mutes subscription with authors either [bob, alice_followers] or [bob, <empty-list>] we could allow for the event cache to provide values of what it has, which would give us the best chance of providing the best experience without degrading when we don't have network access or when relays are slow or whatever.
  >
  > when we don't have bob's kind:3 in the event store it would run mutes' subscription with authors [bob] and, once we receive bob's kind:3 it would add to it the subscription to retrieve bob's follows' mute lists

  Asked whether a mixed list in Rust is written as a tuple or with a `values!` macro, he answered
  (2026-11-04 00:15:36Z):

  > mixed lists: whatever

  The tuple stands.
- A nicer surface for composed subscriptions (Claude Code session
  `8e21731b-60c2-40e5-b578-f0480060d412`, 2026-11-04; times unavailable). Of a subscription that
  maps the reposts of the people he follows to the event ids their `e` tags name, written with a
  closure over `repost.tags.event_ids()` and fed to the `ids` field of a second filter, the user
  said:

  > we need somethinger nicer than this imo

  and, of how:

  > the immediate thing would be to have wrappers on common patterns like "extract all 'e' tags, uniq() them".

  He asked what the mapped result is and whether it could say how often and in what order values
  were named, so that an app can sort a feed:

  > the thing `reposted` has, what type is that; would that type have any way of telling us stuff like "event id x was tagged x times in the events I've seen", or "ids were tagged in this order" -- this would allow someone to decide how to sort the `feed` event, such that we could sort the resulting events by "most tagged" or "most recently tagged", etc etc

  An agent proposed a tally of the events' tags, extractor methods and kind constants. He answered
  (the last bullet's sorted functions are an idea he floated):

  > 1. I need more explanation about what you are proposing for the "tally" 2. an agent is removing `Kind` type; I want just .kinds(6) or kinds(KIND_TEXT_NOTE) 3. I think we should keep the dsl like fava.subscribe(...).flat_map(event_ids) or .flat_map(authors) 4. perhaps a way to do the "tally" thing would be to have other functions besides flat_map like .sorted_flat_map(tagged_events, "chronollogical") or .sorted_flat_map(hashtags, "count")

  An agent then proposed named mapping functions (`event_ids`, `authors`, and the like) passed to
  `flat_map`, plain numeric kinds, and `.flat_map(f).sorted(By::Count|Newest|Oldest)` with a typed
  `By` enum in place of a string. The user approved:

  > these proposal lgtm

  His point 3 keeps `flat_map` with named functions in place of extractor methods, and his point 2
  repeats the plain-number kinds ruling above.

  Asked whether the sorted entries should carry the numbers (how often a value was named, and when),
  he answered:

  > yes, keeing the tag count would be useful for the tagged x times thing

### Peeking at totals

- On 2026-11-02 the user asked for three totals an app can peek at, and said live values are not
  needed if they are hard or costly:

  > things I thing we should be able to peek
  >
  > * total events in event store
  > * total connections and subscriptions
  > * total known relays
  >
  > we don't need live values if it's hard or has perfromance implications

  In the same message, of an agent's proposal for the event store: "fava-event-store getting an
  "unflushed" assumes all event stores would have such a "flushing" concept; that's specific to
  the sqlite one".

- On 2026-11-06 an agent asked "subscriptions: REQs on the wire, app-opened, or both?" and "known
  relays: only relays fava created a connection for, or also those in cached relay lists?". The
  user answered:

  > 1. both, depends on the context
  > 2. 1

  The second answer picks the first option: relays fava created a connection for.

## fava-feed

- The user asked for a feed crate on 2026-10-29: "I want to introduce a fava-feed that is a wrapper
  to consult a feed of events; what I would imagine is that it handles stuff like pagination,
  sorting algorithms and stuff like that, but I'm not sure how to design it, like say if I have an
  app that shows a list of events given a bunch of different subscriptions". This changes the
  2026-09-07 ruling that pagination is out of scope (see fava-subscriptions): pagination is wanted,
  in this crate.
- On sorting the user asked a question, "would it make sense to sort via a closure?"; an agent
  answered that the app orders other than by time, with `fava-live` combinators over the feed's
  events, and the user then asked for the build.
- On 2026-10-30 the user asked: "build it, implement it, test it, document it, add a repl widget
  for it, ensure the DSL of fava-feed is good, ergonomic, and makes sense".
- Related, from before: the 2026-08-24 idea to "aggregate two queries into a single feed", one
  query per relay set, was floated and not settled (see fava-subscriptions).
- On 2026-11-02 (Claude Code session; exact id and UTC message time unavailable) the user, on
  grouping: "fava-feed should proviade a \"don't group me with other subsciptions\" and that's it,
  something like subscribe(....).groupable(false) -- so fava-feed is never \"late-joining\"" (see
  fava-subscriptions). On how the feed finds a relay's position, which changes the 2026-10-30
  design that used the relay's oldest `created_at`:

  > fava-feed doen't need to look up each event to gets its time; only the last event before eose (relays respond in chronological order), then it should just query by its id which should be very fast (O(1), right?)
- On 2026-11-02 (Claude Code session; exact id and UTC time unavailable) an agent asked whether a
  change of a feed's filter should reset the feed. The user answered:

  > I dont understand the question; you mean empty it? no, it should remove what no longer applies and add what does apply I guess

  A filter change does not empty the feed: what no longer applies leaves and what applies is added.
  Earlier, on 2026-06-19 (see wanted capabilities), the user said "perspective changes should reset
  the window (i.e. if I block someone events from that person should immediately be removed from my
  feed)".
- On 2026-11-02 (Claude Code session; exact id and UTC time unavailable), after an agent proposed
  re-paging each changed relay to its old depth after a filter change, the user said:

  > let's not worry about how these changes affect pagination on fava-feed -- I don't care about that part so much

- Asked whether a feed's loaded pages should reset when the user follows someone (the code today
  ends the head, drops its pages and loads afresh), the user said (2026-11-02):

  > no

  The 2026-06-19 "perspective changes should reset the window (i.e. if I block someone events from
  that person should immediately be removed from my feed)" still stands for blocks.

## fava-blossom

- Earlier Blossom requests in NMP / fava v1 (see also Protocols for the 2026-08-19 illustrative
  `blossom.add_media_server(...)` action, and `docs/notes/wanted-capabilities.md` for the 2026-06-03
  to 2026-08-19 history): the user permanently excluded NIP-96 ("I don't want NIP-96 support ever
  (not planned, only blossom)", 2026-06-28) and later deleted fava v1's Blossom support on
  2026-08-19.
- On 2026-11-30 (Antigravity session `728f8477-45a2-4260-b006-aa7aebf65cb6`), the user initiated
  Blossom support in fava2 (`/speckit-assess-shape blossom support in fava` at 09:24 UTC;
  `/speckit-assess-define blossom support in fava` at 09:26 UTC). This changes the 2026-08-19
  deletion: Blossom support is back in scope for fava2.
- On 2026-11-30 15:28 UTC (same session), answering seven scoping questions on Blossom operations,
  multi-server behavior, blob caching, Swift support, HTTP handling, streaming/progress/cancellation,
  and server hosting, the user stated:

  > 1. kind 10063 + upload/get/list/delete
  > 2. upload to one serer for now. Fall-back automatically when download fails.
  > 3. Apps own handling how to cache. For now.
  > 4. swift too
  > 5. keep internal for now; or if theres a sensible http external crate we should use we can use that in both blossom and nip11, etc
  > 6. progress callbacks / cancellation, streaming of data as it comes are desired
  > 7. hosting is out of scope.

- On 2026-11-30 15:28 UTC (same session), the user authorized autonomous end-to-end delivery:

  > from here go ahead and go in autonomous mode all the way to building + testing it throughouly

- On 2026-11-30 16:10 UTC (Antigravity session `728f8477-45a2-4260-b006-aa7aebf65cb6`), the user
  requested `fava-repl` support, showcases, and commands for `fava-blossom`:

  > great, and once youre done ensure we have some proper and well thought out fava-repl stuff that makes it useful, with showcases, commands, whatever makes sense -- dedicate an agent to review existing fava-repl stuff and digdig stuff to understand the reasoning and how I think about it and have an agent decide the scope of what should be done here

  Recorded in [e2e-apps](specs/e2e-apps.md) A143.

## Protocols

- The user requested complete reactive group composition in the README and a showcase
  (2026-11-09, current Codex conversation; exact session identifier and UTC time unavailable):

  > oh, in the readme and in a showcase I want something like "list of groups {bookmarked,admined} by follows of current pubkey" as well as a "feed of groups {bookmarked,admined,membered} of follows of current pubkey" and demonstrate with real pubkeys (like _@f7z.io and _@fiatjaf.com's pubkeys) that should have people they follow with groups they have bookmarked, are admin of, and/or members of. the DSL to make this happen should be relatively good, so let's make sure we have a proper good primitives to express this composition in a nice way

  After the composition discussion, the user authorized execution:

  > implement it all

  This advances the earlier documentation-only content-read proposal to implementation,
  alongside the requested complete composition and real-public-key showcase. The user's
  example syntax remains illustrative.

  The user explicitly clarified the selection operator (2026-11-09 15:39 UTC, Codex session
  `01a1bf4c-f99c-7b10-b2fa-cb9a349b2dd8`):

  > to be clear, I dont mean that they are all bookmarked AND admined AND members -- I meant OR for all of those

- Protocol support belongs to the library, not to app code: there should be "a simple "follow"
  action" from the library, and a button "mustn't own the logic" (2026-07-13, of NMP).
- Protocol meaning stays in its protocol crate, and the entry point knows no protocol: NIP-29
  wording leaking out of the NIP-29 crate into the engine "would be a travesty" (2026-07-26); what
  removing a user from a group means is known to the NIP-29 crate, not the core (2026-07-28); the
  core must not depend on the crates that provide replaceable-event behaviour, "that's the opposite
  of the design we want" (2026-08-13); "fava shouldn't know simple groups crate exists"
  (2026-08-29). The database has no NIP-29 awareness (see fava-event-store).
- The user wants NIP-29 support (2026-07-28), and does not want it cut: "I want nip29, don't fucking
  cut it"; "just because something doesn't have, seemingly, external consumers, doesn't mean it
  should be cut" (2026-08-19). The user then listed NIP-29 support in an MVP that must satisfy
  Mosaico (2026-09-03), and on 2026-09-06 asked to remove the Mosaico MVP and every mention of
  Mosaico; the later holds, so the MVP list scopes nothing here, while the earlier wish for NIP-29
  support stands (see Product).
- What every event needs (filling in what is missing, such as `created_at`, pubkey or id, and the
  app saying "use the active signer" or "use this explicit signer") is not a protocol crate's
  concern: "this is not particular to nip29 in anyway" (2026-07-28). Protocol crates do not pick the
  author (see fava-signer); builders must not pin an author: an invite need not carry one (2026-08-29),
  "eventbuilder shouldn't pin any fucking author on new()" (2026-08-29), and the NIP-02 and bookmark
  crates should not pin one either (2026-08-29).
- A protocol crate may supply where its events go: a NIP-17 crate the DM relays, a wiki crate the
  wiki relays, the NIP-29 crate the group's `h` tag and relays (2026-07-28). Without the NIP-17
  crate there is no DM routing: "no table; if the crate isn't linked the app isn't sending DMs"
  (2026-07-28). Idea, not settled: a drafts crate provides its own routing (2026-07-28).
- An app may build any protocol's events by hand without its crate: "if a developer wants to shoot
  themselves on the foot we need to let them do that" (2026-07-28).
- Crates are drawn around concepts, not NIP documents. Kind 10009 is the NIP-29 crate's; NIP-51 is
  "a dumping ground of completely unrealted concepts", so mutes, follow sets, bookmarks and pinned
  events would be independent crates "whenever we want to support them" (2026-08-12). "there MUST
  NOT BE A NIP-51 CRATE" (2026-08-24); changed on 2026-11-02, when the user asked for a
  `fava-nip51` list primitive that those crates build on (see fava-nip51), with kind 10009 still
  the simple-groups crate's. An agent wrote "NIP document numbering does not define crate
  boundaries"; the user adopted it as a rule and said to record it in the agent rules (2026-08-24).
  Simple groups alone should say "10009 edits? I got them", even without a composition crate above
  `fava` (2026-08-29).
- How a protocol encodes its data (such as kind 0's JSON content, or a long-form article's title) is
  its crate's knowledge, not the shared layers' (2026-08-12). Idea, not settled: each crate
  implements its own conflict resolution for its edits (2026-08-12).
- Protocol crates are simple: NIP-29 "is so big" for something "pretty simple" (2026-08-13); on good
  primitives simple groups "should literally be a couple of lines of code" (2026-08-14); a reactions
  crate "should be an insanely straightforward thing" (2026-07-29).
- Publishing from a protocol crate: the user first said `nip25::react` and the others "should be
  able to take the engine and do the publishing" (2026-08-17 21:09); minutes later the user said
  these events must also come as a primitive "that only constructs the event and returns it", with
  publishing "just a nice wrapper" on it (2026-08-17 21:34), and that "Every capability publishes"
  is "not to be taken literally". The later statement holds. A publish wrapper on top stays allowed:
  the user asked for `group.publish` (2026-07-28, 2026-08-17) and sketched `reactions.react(event,
  "👍").as(mySigner).publish()` (2026-08-19); on 2026-08-28 the user said simple groups "should
  return the event builder", "likely the norm", without saying whether a wrapper stays.
- A reactions crate "wouldn't roll it's own functionality", only package the primitives (2026-08-19,
  pseudocode); one way of signing, querying and publishing is in Product.
- The user wants crates that provide actions such as `nip02.follow(bob)`,
  `nip29.bookmark_group(...)`, `nip65.add_read_relay()`, `blossom.add_media_server(...)` and their
  opposites, the names being examples (2026-08-19). Idea, not settled: higher-order builders like
  `fava_article::new()`, an article with title and content set and then published (2026-09-03).
- Apps should not have to pass the engine into every protocol call: "we want to avoid having to pass
  around engine = ... in a million places beyond nip29 obviously" (2026-08-12).
- Registering a protocol crate's edit handling (first Fava): the user first selected
  self-registration when the crate is linked; later that day an agent proposed an explicit
  `with_simple_groups()` builder call and the user agreed ("Yes."); the user asked whether
  forgetting it could fail loudly, and agreed that compile-time enforcement is not worth it
  (2026-08-29). The later statements hold. Ideas, not settled: simple groups says "when a 10009
  event is edited, call these functions"; an edit records the kind it affects so the right handler
  applies it after a restart (2026-08-29).
- An app using a protocol crate buys into what the crate owns and should not need to know its
  internals (2026-08-29).
- Protocol values compose through ordinary queries: an app uses "the normal live query shape" rather
  than a special group-discovery demand, which should be killed ("kill group_discovery_demand
  obviously", 2026-07-29) (idea, not settled: `nip29::query([relay1, relay2])` with
  `groups_where(nip29::member_is(...))`, same day); protocol crates build ordinary queries with
  typed wrappers on top, and a group observation is "mostly, a wrapper around" the ordinary observe
  (2026-08-12). The design should allow crates like simple groups to provide a DSL that turns into
  queries, for example groups saved by the people the current account follows, and map events to
  values such as `metadata.name` (2026-09-03). Examples of the minimal boilerplate wanted: a
  subscription whose authors are `fava_nip02::followed_by(current account)` (2026-09-06,
  pseudocode), reactive follows of several people (2026-09-07). The user asked whether following
  someone new re-subscribes a subscription fed by the follow set (2026-09-10). Mapping one live
  query's output into another is an idea in fava-live.
- On 2026-11-02 (Claude Code session; exact id and UTC time unavailable) the user was shown what an
  app writes today for a feed of the people the signed-in account follows:
  `follows(&scope, Live::fixed(BTreeSet::from([me])))`, then
  `followed.map(|keys| vec![Filter::new().kind(1).authors(keys)...])`, then
  `Feed::new([scope.subscribe(FilterInput::live(filters))])`. The user said:

  > that's a lot of boilerplate...
  >
  > I wish it were something more like
  >
  > follows = follows(&scope, scope.current_account) // scope.current_account is a live query such that if I change the currently logged-in account it would use that account
  >
  > feed = Feed::new(fava.subscribe({ kinds:[1], authors: follows))

  The words bear on fava and fava-observations as well. An agent then proposed a live-filter type
  whose `authors` and `kinds` alone could be live; the user asked, the same day:

  > live authors and kinds fields? why isn't the whole filter live?

  The agent revised it so every field took either a fixed value or a live one; the user asked:

  > why either a fixed value or a live value? why not always a live value only? is there a cost to supporting the ability to change filter live that I'm not understanding?
- On 2026-11-02 (Claude Code session; exact id and UTC time unavailable), about the follows of the
  current account, the user said:

  > What if alice follows someone outside of the app? We should react to outside follows too
- On 2026-11-02 (Claude Code session; exact id and UTC time unavailable) the user asked about a
  filter the app keeps and changes later:

  > can't I just do something like
  >
  > let current_accounts_follows = follows(....)
  > let filter = Filter::new().kinds(1).authors(current_account_follows)
  > let feed = Feed:new([fava.subscribe(filter)])
  >
  > and later do
  >
  > filter.kinds([1, 30023])
  >
  > and feed automatically becomes correct?

  A question in pseudocode; it bears on fava-observations and fava-feed as well. How a feed takes
  such a change is under fava-feed.
- On 2026-11-04 (Claude Code session; exact id and UTC time unavailable), about the filter's kinds,
  where an agent had reported that `filter.kinds([1, 30023])` does not compile because kinds were
  wrapped in a `Kind` type, the user asked:

  > a filter's kinds().... can't it just be a number or array of numbers? insstead of having to do kinds(Kind::from(<actual-number>)) -- is there any benefit from having that `Kind` type at all?

  An agent proposed keeping `Kind` with number conversions; the user rejected it:

  > no, I don't like it; is_*() functions should just be helpers or something; I dont want to fucking have to wrap simple numbers for no reason. and TEXT_NOTE and shit like that could just be constants like const KIND_TEXT_NOTE = 1....

  This changes the earlier expectation that a kind is a wrapped type: a kind is a plain number
  everywhere, with named constants and helper functions.
- An agent asked the user to confirm that normal apps use friendly domain helpers while advanced
  apps can compose the underlying live query; that asking for the groups some people saved
  authorizes reading the relays in their kind-10009 entries, subject to relay policy; that malformed
  values are left out of typed results but stay visible through diagnostics; and that who
  contributed a value, such as who saved a group, is kept and exposed; the user agreed to each
  (2026-08-12).
- Follow and list edits, first reapplied on newer versions and then built on the best-known version
  at publish time (see fava-publications).
- A follow made offline shows in the app's follow list at once (2026-08-12).
- Adding a follow to an existing list is pushing a new `p` tag onto it (2026-08-15).
- Lists may mix public and encrypted items; existing encrypted content may use NIP-04 or NIP-44,
  both are supported, and a list is re-encrypted with NIP-44 when saved; encrypting event payloads
  is a reusable primitive beyond lists (2026-08-12). Signer encryption was not to be done yet
  (2026-09-24); on 2026-11-02 the user asked for NIP-04/NIP-44 encryption and decryption in signers
  (see fava-signer).
- The first list, when none exists, is "just an empty event" with the addition, encoded by the crate
  (2026-08-14).
- Recording an edit whose protocol code is unavailable is "a stupid requirement that IS NOT NEEDED";
  this "should be so simple" (2026-08-13).
- A public edit to a list with encrypted content does not read the content: "we just add the fucking
  tag" (2026-08-13).
- An agent recommended dropping a follow-specific action wrapper and returning the ordinary
  publication result; the user agreed (2026-08-15).
- For list-edit primitives: "let's not go too into YAGNI territory; let's produce a properly
  architected, properly scoped, reusable/composable set of primitives" (2026-08-12).
- Naming: "remembered/forgotten groups is a terrible name" (2026-08-12); an error type per event
  type such as `ContactListError` is wrong, and "anything "Evidence" is a terrible name"
  (2026-08-23); the user recalled agreeing to call things `FollowList` and to ban `Evidence` as a
  name anywhere (2026-08-26). Simple groups use simple-groups terms only, not plain "groups", with a
  clean break (2026-08-24), and remaining uses of "Group" were to be checked (2026-08-24).
- A typed read of a list (such as a bookmark list) is the obvious DSL (2026-08-25). Bookmarking
  takes an event object, one function whatever the kind; add and remove are enough; an app never has
  to register internals; a `.by(my_public_key)` is unnecessary (2026-08-25).
- NIP-29 group events carry the `h` tag before signing, and ideally apps carry neither the `h` tag
  nor the target relay (2026-07-28); a group object's publish adds the `h` and publishes to the
  right relay (2026-07-28, 2026-08-17: `groups.publish(...)` in the group crate). There are no
  "foreign" kinds (2026-07-28); no content kind is special in a group (2026-08-28); preparing an
  event for a group works for any kind: an agent asked, the user agreed (2026-08-25).
- The NIP-29 crate must provide publishing, removing users and join requests; it is in scope
  (2026-07-28). The group moderation events (kinds 9xxx) need BDD scenarios (2026-07-28).
- A group can be on several relays: "I want to be able to provide multiple relays as part of a
  single group" (2026-07-29). An agent asked whether a group value may lack relays or must have at
  least one by construction; the user chose at least one (2026-08-24), for the group value, after
  saying that refusing empty relay lists belongs in a lower layer (2026-08-12, see Relays). An empty
  group id is refused at construction: the user selected that option (2026-08-25). The user asked
  how a user says what defines "group1" from their perspective (2026-09-03).
- Relay-signed group state may differ between relays; surface each relay's version and let apps
  navigate divergence (2026-07-29).
- A group's relays are a plain array, not a wrapper type (2026-08-12, 2026-08-17). Canonicalizing
  and deduplicating relays belong in a lower layer (see Relays); collapsing duplicate relays in the
  group value is "kinda yagni" (2026-08-25).
- Simple-group construction takes "just a fucking string and a relay string" (2026-09-30).
  "the normalization better not be coded in the simple groups; simple groups should obviously
  know nothing about how to turn the url it received to the relay url -- that belongs wherever
  is curreltny being done". The user asked for a proposal via a subagent.
- Later the same day the user clarified the constructor's relay input: "so the api would then be
  simplegroup:new("id", ["relay1"]), right? always an array, right?" (2026-09-30). Always a
  relay collection, including for one relay; this narrows the earlier "a relay string" wording.
- An event can be in several groups; a design that cannot do that is broken (2026-08-26). Idea, not
  settled: simple groups extend the event builder (`.simple_group(group1).simple_group(group2)`) so
  publishing reaches the right relays without naming them (2026-08-26). After adding groups it must
  remain an event builder, not a wrapper (2026-08-26). An agent explained that relays added to a
  builder are kept as local delivery data outside the signed event; the user agreed (2026-08-26). A
  caveat that relays may not honour several `h` tags "shouldn't be said either yes or no"
  (2026-08-27). An agent proposed that adding a group to a builder return the builder or the
  existing generic relay-route error, with no simple-groups error of its own; the user agreed
  (2026-08-26).
- Simple groups return the event builder, mutable until signing, and protocol helpers in general
  keep returning an event builder (2026-08-26, 2026-08-28); NIP-29 appends its relays to the event
  builder, and naming relays at publish time "must not be necessary", so no `.to(relays)` is needed
  at publish; the builder should also take a raw unsigned payload (2026-08-28). Later, of publishing
  in general: relays named explicitly go with the builder,
  `fava.publish(builder.with_relays([relay1, relay2]))`, routing being automatic otherwise
  (2026-09-06); idea, not settled: `fava.scoped({ relays: [1, 2] }).publish(builder)` (2026-09-07);
  scoping is "a single cohesive verb" for publishing and subscribing, one scoped call carrying
  account and relays (2026-09-10, 2026-09-17). None of these withdraws the 2026-08-28 wish; which
  holds for a protocol crate's relays was not settled until the 2026-11-09 answer below.
- On 2026-11-09, the user replaced the event-builder extension with a group-owned publishing
  call and answered the two remaining proposal questions (Claude Code session
  `2d8c4ab5-3119-4060-b120-6b5022b24451`, transcript location 517; exact UTC time unavailable):

  > to publish we could do:
  >
  > Q1.
  > group.publish(&fava, event_builder).start() -> instead of an .simple_group(...) in the event builder. It sets the h tag (if it wasnt set), and calls with the appropriate relays function so it publishes to the correct relays
  >
  > no need to change fava.* with simple groups functions
  >
  > Q2. A, trust what the group's relays return.
  >
  > Q3. B, for now; we'll need to revisit this.

  Q2 chooses trusting state returned by the group's relays, without requiring the NIP-11 `self`
  key as author. Q3 keeps exclusive-relay reads: an app's own event appears after a group relay
  accepts or returns it; the user explicitly left this choice for later reconsideration.
- In the 2026-11-09 takeover, asked about metadata signed by the same key with the same group
  ID, version t1 only on relay A and newer t2 only on relay B, the user chose:

  > Preserve each relay’s version

  This required the A-only read to retain A's version while an ordinary unscoped read kept
  the globally newest version. When the required generic replacement change was identified,
  the user directed:

  > let's agree on what the right design for that fix is; don't yolo/hack it

  Current Codex takeover conversation; exact session identifier and UTC message times
  unavailable. The answer did not itself choose the result of a read restricted to both A and
  B. The later temporary deferral below supersedes implementing this requirement for now.
- Later in the same 2026-11-09 takeover conversation, the user deferred separate metadata
  versions and asked to preserve the discussion:

  > lets make a note of all this and for now, move on without the ability to keep different versions of the metadata; latest relay to give us a metadata wins. For now.

  Current Codex takeover conversation; exact session identifier and UTC message time
  unavailable. The user wants one metadata value for now and the per-relay design recorded for
  later.
- The user then clarified the temporary metadata rule in the same 2026-11-09 takeover
  conversation:

  > latest created_at wins; which is what fava-events serves us anyway, right? it shouldnt be up to the fava simple groups crate to choose since we are just asking for the coordinate of the metadata events, right?

  The immediate correction was:

  > not the coordinate itself... the filter...

  Current Codex takeover conversation; exact session identifier and UTC message times
  unavailable. This resolves "latest relay" as latest `created_at`, using the ordinary filtered
  query and generic event selection; `fava-simple-groups` does not choose or rank versions itself.
- On 2026-11-09, the user put query limits under the caller's control and asked for the README
  to describe the proposal:

  > the limit its up to the caller to establish... update the readme based on the stuff we've discussed and found to reflect the current proposal

  Current Codex takeover conversation; exact session identifier and UTC message time unavailable.
- One public path per function, not both a module path and a root re-export (2026-08-27);
  `from_relays` should be `new`, fixed completely with no backwards compatibility (2026-08-27).
- Group relays: the user asked whether fava could follow a live relay list instead of simple groups
  (2026-09-17 11:41); simple groups do not support live relays either, since live relays were
  removed (see fava-scope).
- NIP-29 `previous` tags are skipped for now (2026-09-07).
- A protocol crate decodes its protocol and checks nothing else: no signature verification, id
  construction, event size or tag counts in a simple-groups crate (2026-08-24); "ANYTHING THAT IS
  NOT WITHIN THE CONCERN OF FUCKING NIP29 IS OUT OF THE FUCKING CONCERN OF THIS FUCKING CRATE"
  (2026-08-24); an agent's rule that decoders decode only NIP-29 meaning and verify no trust, ids,
  signatures or bounds was to be generalised "to ANY other crate" (2026-08-24). The NIP-29 crate
  sees an event only after ingestion verified it (2026-08-12). "always err on the side of validating
  LESS than OVER-validating" (2026-08-26). Empty or oversized inputs go to the relay as given,
  sending what the developer built: "minimum validation" (2026-08-28). Broken events still work:
  fava-follows reads the valid `p` keys of a kind 3 with junk rows, and adds a key by keeping the
  event as-is and appending the tag (2026-09-03).
- A protocol crate has no error for things it does not own: simple groups has nothing to do with
  validating queries (2026-08-24); a query cap is not the crate's, which forwards a query error
  "as-is to the app" (2026-08-26). A required limit on group content queries is rejected (see
  fava-subscriptions). Read and write limits an agent added are "made up and arbitrary", though the user
  was "ok with that" if some limit is needed as a shortcut (2026-08-24).
- The user asked for a kind 0 profile crate (2026-11-05): "I want to have a fava-profile crate that
  gives me a nice dsl around reading someone's profile and editing my profile, something like
  `let myProfile = fava_profile::new().name("Pablo").image("<some-url>").banner("<some-url>")`;
  it should be possible to edit my profile like with
  `let myProfile = fava_profile::from(some_existing_event)`, `myProfile.bio("my new bio")`,
  `fava.publish(myProfile)`; it should be based on event builder so it inherits the same properties
  it does; to read the profile ideally I would be able to do something like
  `let profile = fava_profile::wrap(some_profile_event)`, `println(profile.name)`; explore, and
  propose a dsl that is rust idiomatic and coherent." The spellings are his examples; the DSL is
  the agent's to propose. He then asked to "add a generic get/set". Asked whether to name fields
  `about`/`picture` or `bio`/`image`, he answered "whatever the nip says, I think it is
  about/picture, yes". Asked whether `set_nip05("f7z.io")` should store `_@f7z.io`, he answered
  "yeah". On wrappers such as `Profile` he asked: "can't it like inherit from EventBuilder so that
  if a new method is added to it `Profile` automatically gets it?" (2026-11-05, see
  fava-event-builder). He then said (2026-11-05): "btw, there was a PR on the nips repo proposing
  putting the json contents of kind:0s as tags as well in the event since that is more correct. I
  want the fava-profile to read/write both as json-stringified content as well as tags".
- On 2026-11-30, the user asked for NIP-5D napplet support, noting Opensidian as the first
  consumer:

  > I want to have support for napplets (Nip-5d) -- the first consumer would be opensidian

  In the same conversation, after an agent presented three scope options (Option A: read-only
  NIP-5D manifest resolution; Option B: full manifest, Blossom loading, and NAP capability
  brokering; Option C: defer), the user chose Option A for now and noted that Blossom support is
  being developed separately:

  > option A, or now.

  > the blossom work is being done right now btw; it will land in master when its done

  Current conversation (2026-11-30); exact session identifier and UTC message times unavailable.
  Recorded in [fava-napplets](specs/napplets.md).
- On 2026-12-06, an agent noted that `SimpleGroupPublish::publish` in `fava-simple-groups` took
  `impl Into<EventBuilder>`, so passing a finalized `Event` or `&Event` compiled and silently
  stripped its `id`, `pubkey`, `created_at`, and `sig`, re-authoring it under the publishing
  session's keys, and proposed tightening it to drafts only (`impl EventBuilderExt +
  Into<EventBuilder>`, option 2). The user agreed, saying already-signed events can go through
  `fava.publish(signed_event).only_on_relays(...)`:

  > I kinda like option 2 as a way to not accidentally publish someone else's event with the user keys -- but not sure if there's a lot of machinery involved in supporting that. I don't care about group.publish() supporting publishing someone else's event. doing fava.publish(signed_event).only_on_relays.... would be totally fine

  Current conversation (2026-12-06); exact session identifier and UTC message time unavailable.
- On 2026-12-06, an agent asked four design questions for `fava-simple-groups` NIP-29 group state
  reads: (1) whether `metadata`, `admins`, and `members` should all be per-relay with no
  group-wide `metadata` read; (2) whether all three state snapshots should keep `event_id`
  alongside `relay_pubkey`; (3) whether to track one newest state event per `(relay, group)` per
  state kind instead of unioning entries across multiple signers on one relay; and (4) whether to
  include Swift/UniFFI bindings for all three per-relay state reads and their subscription
  lifecycle/progress visibility. The user answered:

  > decisions 1: yes, make all three per-relay (no group-wide metadata)
  > 2. yes, keep event id
  > 3. yes, one event per relay/group
  > 4. include

  On question 3, the user ruled against defending against multiple signers on one relay:

  > it's ok; we dont need to defend from the relay sending different events for the same group id with different pubkeys; this is a yagni defense -- nip29 already trusts the relay so this is useless

  Current conversation (2026-12-06); exact session identifier and UTC message times unavailable.
  This changes the 2026-11-09 temporary group-wide single-metadata read: all three state reads
  (`metadata`, `admins`, `members`) are per-relay, retain `event_id` and `relay_pubkey`, and track
  one newest state event per `(relay, group)` per state kind. Per-relay retention of divergent
  replaceable events signed by the same key across different relays remains deferred in
  `fava-events`.

## End-to-end apps

- On 2026-12-10, Pablo renamed the selected commands list in the `fava-repl` history picker:
  “rename to "Commands" (no "added")”.

On 2026-12-10, Pablo asked for showcase names in `fava-repl` history and moved the selected
commands below the history list.

> store and show the showcase (if one was used) that was in that session. When the showcase matches the existing showcase (if there is one), use an accent color for those sessions. Show exclusively the file name like tools/fava-repl -c /dev/null examples/fava-repl/showcase/simple-groups-chat/simple-groups-chat.fava should show "simple-groups-chat"
>
> also, put the selected command list under the history instead of on top.
>
> Never show "unknown session", if there's nothing to say don't say anything.

- On 2026-12-10, Pablo asked for alignment in the `fava-repl` history picker:
  “also can't the labels and whatnot be properly indentend so they are aligned?”

- On 2026-12-10, Pablo asked for visual cues in the `fava-repl` history picker:
  “all the stuff you did has literally zero visual indication thart I can do any of this toggling, left/right navigation; it's very unclear; I don't want a bunch of legends indicating the possible keys; I want proper visual cues that make the flow obvious. Show dont tell.” He added “including, but not limited to, using colors”.

- On 2026-12-10, Pablo asked for `fava-repl` history to identify the session for each entry:
  “I want the history to show next to each line, in muted color, the session the item belongs to”.

On 2026-12-10, Pablo asked for history jumps and ordered command replay. His later request
above changes the position and heading of the selected commands list.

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

- On 2026-12-10, Pablo asked for the NIP-29 showcase: “allow me to just do `/chat [channel]`
  instead of requiring me to join first” and “I also want a command to view `/info [channel]`
  which should show me metadata, admins, members, etc”.

- On 2026-12-09, while viewing the NIP-29 showcase roster, Pablo asked: “would be nice to see
  kind:0 names instead of raw pubkeys...”. `/info` shows each administrator and member's kind-0
  display name when available, otherwise a shortened pubkey; administrator roles stay beside the
  name.

- On 2026-11-25, Pablo asked to make `/profile` available across the showcases: “let's make the
  /profile command registered as part of the preset that all the showcases use so /profile is
  available throughout”.

- On 2026-11-25, Pablo asked for prompt history across sessions, Up/Down recall, and
  Ctrl+R regex search that lists matches and allows selection with Up/Down.

- On 2026-11-25, Pablo asked where reusable showcase commands should live and proposed
  `/profile` to publish a kind-0 profile. He wanted Name and Bio fields with Up/Down or
  Tab/Shift+Tab navigation and Enter to submit, plus inline field arguments that publish
  without opening the form. He approved implementation with “make it so”.

- On 2026-11-25, Pablo asked for `/help` to describe the commands. He pointed to DigDig's
  help output as an example and suggested bright command names with muted descriptions.

- On 2026-11-24, Pablo asked for proper output from all commands in the
  NIP-29 showcase instead of JSON dumps.

- On 2026-11-24, Pablo asked for readable colored output from the NIP-29 showcase's
  `/list-groups` command. He shared a screenshot of the JSON list and a closed-group join
  that ended with `expected 1, got 0`.

- On 2026-11-24, Pablo asked for `/help` to show all commands registered by the script.

- On 2026-11-24, Pablo asked how a `fava-repl` showcase could provide its own interactive
  commands. He illustrated it with a barebones NIP-29 client and a chat prompt that sends typed
  messages, shows incoming messages, and returns to normal REPL mode on exit. He asked for
  an implementation proposal. [Original request](../.specify/assessments/fava-repl-client-commands/intake.md)

- Remove successful-write notifications from the traffic display (2026-11-11, Codex session
  `01a1b12a-ba9f-7aa2-824b-3905e6213c85`; exact UTC message time unavailable). The user
  questioned why `✓ write completed` appeared despite not being socket traffic, then rejected
  that display:

  > that's retarded

- Presentation cards and explicit live references (2026-11-11, Codex session
  `01a1b12a-ba9f-7aa2-824b-3905e6213c85`; exact UTC message time unavailable):

  > looking at this makes me think that we could have a nice text widget that allows a showcase to render a more professional looking, styled card, with background, padding, more visual hierarchy, what do you think? would that be worthwhile having like a PresentationWidget::new(....) kind of thing on fava-repl?

  > can we make the widget render just in place if it's not assigned to anything?

  The user illustrated an unassigned card followed by `$a = 1` and `$b = 2`, then an assigned
  card containing `$a` and a later `$a = 2`. Asked whether that value should follow the binding:

  > yeah, follow $a automatically; is that possible without too much machinery?

  The user authorized the presentation and live binding updates:

  > ok, let's make all this happen

- The close-on-EOSE showcase explains its actions and pauses for observation (2026-11-11,
  Codex session `01a1b12a-ba9f-7aa2-824b-3905e6213c85`; exact UTC message time unavailable):

  > let's use print!() to make this script more explanatory; use `input!("Press enter to continue")` as a way to add interruptions so the user running the showcase sees what's going on; the idea is that we will be able to run the showcase in a way that the shwocase explains what's happening and what the user should pay attention to that demonstrates what we're trying to demonstrate

- Keep `$pool` off the status bar where it is defined (2026-11-11, Codex session
  `01a1b12a-ba9f-7aa2-824b-3905e6213c85`; exact UTC message time unavailable):

  > whatever defines $pool should `/hide $pool` so it doesn't show up on the status bar

- Self-contained disposable relay commands and session exit cleanup (2026-11-09, Codex session
  `01a1b12a-ba9f-7aa2-824b-3905e6213c85`; exact UTC message time unavailable):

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

  The syntax is illustrative. After an explanation that the TTL also expires during a healthy
  REPL session, the user authorized the work:

  > make it so, clean, dont overengineer, simple and properly built

- The followed-group showcase must present a readable live group list, so the user can judge
  the result (2026-11-09 18:17 UTC, Codex session `01a1bf4c-f99c-7b10-b2fa-cb9a349b2dd8`):

  > the examples/fava-repl/showcase/simple-groups-followed showcase simply shows me a bunch of json dumps instead of showing me a nice list of groups in a widget; I would expect maybe a nice widget like SimpleGroupListWidget or something like that -- as it is right now I have no idea if this works or not tbh

  `SimpleGroupListWidget` is the user's illustrative name. The required outcome is an
  inspectable group list in the showcase, rather than JSON dumps.

- The user requested the same named-object REPL workflow for NIP-19 support:

  > use digdig read 01a1780b-0cf6-7f11-89b2-565b3818b4dd/transcript to see what I requested for the e2e repl
  >
  > I want the same for nip19 support using fava-nip19 crate with commands like /encode $event1 [note1|nevent1|naddr1] or /encode $bob [npub|nprofile] or /decode naddr1.... /decode nevent1.... etc etc

  2026-10-27, current Codex conversation; exact session and UTC message time unavailable.
- Told that the object-shaped REPL could not write `Nip19::Nprofile { public_key, relays }` for
  want of struct-literal syntax, the user approved an agent's offer of it ("Struct-literal syntax
  in the REPL, so `Nip19::Nprofile { public_key: $bob, relays: ["wss://a"] }` works … matches Rust
  exactly and works for any struct or enum variant"):

  > sure

  2026-10-28, Claude Code session `db811207-3f40-4f03-ae87-698c2e5b1d16`; exact UTC message time
  unavailable (e2e-apps A11, A93).
- `/account add-signer` accepts both private-key encodings and returns both public-key encodings:
  "add-signer should support both nsec and hex!" and "and the result should show me npub: <npub1....> as well as pubkey: <hex-pubkey>"
  (2026-10-27, current Codex conversation; exact session and UTC message time unavailable).
  Changed by the 2026-11-05 entry under "End-to-end apps" for what a method result prints, and by
  the 2026-11-06 entry there: the REPL does not invent `npub` or `nsec` members either.
- The user asked for password-protected keys in the e2e REPL's `/account add-signer`:

  > we should add support for this to the e2e repl like
  >
  > /account add-signer ncryptsc11...
  > Password: *****

  2026-10-27, current Codex conversation; exact session and UTC message time unavailable.
- The key vocabulary applies consistently throughout the product:

  > public key is ALWAYS hex
  > secret key is ALWAYS hex (and should be called "private key", not "secret")
  >
  > nsec => bech32 private key
  > npub => bech32 public key

  2026-10-27, current Codex conversation; exact session and UTC message time unavailable.
- The user asked for an event-builder e2e REPL and to start by designing its README:
  "I want to make an e2e repl for it as well -- let's design the examples/e2e/event-builder README -- $prime-context $write-readme"
  (2026-10-27, Codex session `01a1780b-0cf6-7f11-89b2-565b3818b4dd`; exact UTC message time
  unavailable).
- The user then described named, inspectable and editable event drafts, assigning an account's
  public key, signing the named event, and inspecting it again. The spellings are illustrative:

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
  unavailable.
- The user then supplied an implementation plan for that REPL and directed it be implemented:

  > A previous agent produced the plan below to accomplish the user's task. Implement the plan in a fresh context. Treat the plan as the source of user intent, re-read files as needed, and carry the work through implementation and verification.

  2026-10-27, current Codex conversation; exact session and UTC message time unavailable. The plan
  was an agent's; the user directed that it be implemented. Its requests of the REPL: variables
  hold either a frozen result or a reference to an object (an account owned by `fava-accounts`, or
  an event kept by the app); `$alice = /account new`, `$event1 = /event new`, `$event1.kind = 1`,
  `$event1.content = "hello world"`, `$event1.tags = [["t", "nostr"]]`,
  `$event1.tags << ["client", "repl"]`, `/sign $event1 $alice` and `/inspect $event1` work with
  several accounts and events at once; editing a completed event changes only the assigned field,
  so its existing id and signature stay even when the event becomes invalid; the right-hand side
  of an edit is one JSON value or one complete reference; account and event operands of `<<` stay
  typed, their tagging rules are left to `fava-event-builder` and are not built now; relay
  publishing experiments are deferred; `EventBuilder` gains output-only `Serialize` for `kind`,
  `content`, `tags` and `created_at`; the new package is `fava2-event-builder`. The plan's signing
  section is recorded under fava-signer. The plan retained `/expect-failure`; that was changed
  by the user's answer below.
- The user answered the question of which expected-failure interface the merged result should
  use. The question was: "A concurrent change on master removed `/expect-failure`, adding
  `$err = /command` followed by `/expect $err.error == true`. Your implementation plan explicitly
  retains `/expect-failure` for commands, assignments, and appends. Which interface should the
  merged result use?" The user answered:

  > Keep master’s error capture and /expect; apply it to the shared executor (Recommended)

  2026-10-27, current Codex conversation; exact session and UTC message time unavailable. This
  changes the plan's `/expect-failure`: there is none, and `$e = ...` capture and `/expect`
  (e2e-apps A48 to A51) apply to commands, assignments and appends alike.
- Asked whether the plan's app-owned `/event` and `/sign` should follow the shared-command ruling
  recorded below (Command meaning across e2e apps), the user answered:

  > Use shared command modules, as recorded on master (Recommended)

  2026-10-27, current Codex conversation; exact session and UTC message time unavailable. The
  plan placed `/event` and `/sign` in the new app; they are shared `e2e-repl` modules that
  `fava2-event-builder` mounts (e2e-apps A52).
- The user then asked to move signing under `/event` and to add validation:

  > move /sign into `/event sign event [account]`
  >
  > and add `/event validate event` too

  2026-10-27, current Codex conversation; exact session and UTC message time unavailable. This
  changes the plan's `/sign $event1 $alice` above: the shared command is `/event sign`, `/sign`
  is removed, the account is optional, and `/event validate` is new (e2e-apps A73).
- The user clarified what omitting the account of `/event sign` means:

  > obviously when no account is provided it uses the default fava scope (i.e. fava.default().sign(event))

  2026-10-27, current Codex conversation; exact session and UTC message time unavailable.
  Omitting the account signs through `fava.default()` (e2e-apps A73, fava A22).
- An e2e app is a real app the agent itself runs to validate things end to end; one that is never
  run has no point (2026-08-16, about NMP's single consumer test app). An agent then said it does
  run the app; the user answered that that app's UI did not matter as long as it is actually run.
- An app that publishes shows the event id, the relays routing chose, and the relays it published to
  with their status and OK message verbatim (2026-08-17, for that app).
- The e2e app drives the library's design: make the consumer surface sleek, put corner-case features
  into the app, and "build towards what a really good interace would look like", not towards the
  library's current surface (2026-08-19). An agent proposed keeping both the new Rust app and the
  existing test app; the user agreed ("yes, we should keep both"), adding that the test app's 13k
  lines "kinda of points at the problem" (2026-08-19).
- The point of an e2e app is to prove the library's direction and that building a client with it is
  a good developer experience; any blocker is an immediate stop, with no machinery built around
  library problems (2026-08-24). The app is "just a DX tester": if something in the library "sucks",
  stop and fix the library, never bend the app around it (2026-08-26, 2026-08-27).
- The user asked whether the REPL app had been exercised for real: connecting to a relay, creating a
  group, publishing and reading events (2026-08-24). An agent admitted it had run only automated
  tests with in-memory test doubles and asked whether to run it against a real relay; the user
  answered "of course! that's the whole point of this thing!" and told it to start a local croissant
  relay and use it (2026-08-24).
- That single test app was to be "a full e2e real app, with no hacks, that is actually run for
  real", whose goals include finding poor DX, APIs that need to be better, less boilerplate and
  better DSLs (2026-08-24).
- The live test must not be opt-in: that is the test that makes the app worth something
  (2026-08-26). There is a croissant relay the agent can run at any time; generate the nsec (with
  fava, or `nak` to prove an existing nsec works); create the group with fava itself: "we are
  FUCKING TESTING THINGS!" (2026-08-26). Those run instructions belong in the app (2026-08-26).
- The simple-groups app should live in `examples/simple-groups`, with a README for someone building
  an app on NIP-29 (2026-08-27). Changed on 2026-09-03: example apps go under `examples/e2e`, one
  per thing an application does, e.g. publishing, each README showing how it is done. Changed on
  2026-10-28: one REPL whose showcases, each with its own README, are the things an application
  does (the last entry of this section).
- When the library changes, the user repeatedly asked for the e2e apps to be updated and extended
  with new functionality (2026-08-27, 2026-08-29), each time for one change.
- E2E apps "do real things": usable by real users, barebones but usable, probing all or almost all
  the public functions and methods of the crates they probe (2026-08-27).
- An e2e app is a REPL a person can use to do something meaningful and experience the API, not an
  app without user input; it has a proper REPL crate, "not hand rolled garbage"; when arguments are
  missing it asks for them (2026-08-27). It can also run scenarios as a sequence of REPL commands,
  with some way to check results; the user illustrated `=> $variable` capture and a `dump` of the
  captured variables for an outside script to check against the relay it launched, and said the
  commands were "completly made up" (2026-08-27). So one app is at once a way to try a feature, an
  e2e test, and a way for agents to debug fava for real without mocks (2026-08-27).
- DX failure is as bad as a crate that does not work: apps check that nothing needs ceremony,
  bending over backwards, or doing what fava should provide. "This is absolutely fundamental." The
  README showcases, to an external developer, how the app does things with fava (2026-08-27).
- Idea, not settled: the harness is the REPL receiving a list of commands and running them with no
  pty, so a command that would need input fails and the script is known broken (2026-08-27).
- An idea from the user: with dozens of similar apps, build the REPL, replay, UX and common commands
  (login, relays) once in a reusable crate, e.g. under `examples/crates/`, so each app keeps only
  its core ("just an idea", 2026-08-27); the user asked again whether login, relays and other common
  primitives should be shared crates all REPLs use (2026-08-28). An agent then proposed shared REPL
  infrastructure that each app composes, started as its own slice; the user agreed ("I agree with
  your approach") and asked why it had not started (2026-08-28).
- In the simple-groups REPL, the kind of a group post is not optional with a default: "no content
  kind should be treated special" on NIP-29 groups (2026-08-28). An agent proposed that a required
  argument is prompted for interactively when omitted and fails in replay; the user agreed
  (2026-08-28).
- Automated runs use made-up keys; no-echo-only secret entry is no reason not to automate ("just
  make up some stupid nsec and use it!", 2026-08-28).
- The REPL has a nice UI with colours: a polished REPL (2026-08-28). An agent showed concept
  screenshots; the user agreed to build them (2026-08-28).
- E2E apps are testing surface: all their data, private keys included, is test data ("ALL of these
  data will be testing including the fucking private keys"), and no security guardrails are added to
  them (2026-08-28, 2026-08-29). The user rejected the agent's premise that private keys must never
  enter output, and later called such guardrails "YAGNI" (2026-08-30).
- The user first asked for one app for "everything account related" (2026-08-30). Changed the same
  day: that is too big for one app; an account app covers the account and what is immediately
  related, such as publishing with the right account and queries recompiled when the account
  switches for a filter using the current pubkey. An agent proposed removing profiles, contacts,
  relay lists, NIP-05/NIP-11, bookmarks and HTTP work entirely; the user agreed and told it to apply
  the revised plan (2026-08-30).
- Keeping an eye out for poor DX is the main goal of e2e apps (2026-08-30).
- The single test app should be replaced by many e2e apps (2026-08-30), first by breaking it into
  logical apps and migrating its scenarios (2026-08-31). An app talks only to the boundaries app
  developers normally use, never directly to a relay; the single test app was deleted (2026-08-31).
  Changed on 2026-09-02: e2e apps are built from scratch and the old test app is ignored.
- E2E rule (MUST): never bend the e2e app to accommodate bad DX; fix the library. Questions to ask:
  could the library offer something better; does the app artificially reduce what the feature allows
  (e.g. a limit on logged-in accounts); is there boilerplate (e.g. the app remembering the current
  account to pass it on every call) (2026-09-01).
- An app or a test using a stopgap API is no reason to keep it (2026-09-02).
- For fava2: gather the API shapes the user described as a consumer into example apps in
  `examples/e2e/<vertical>` whose READMEs show how an application does each thing, and bring the
  REPL harness over from fava (2026-09-03); at first the apps were "not going to build against
  anything". Changed on 2026-09-08 (below): the sketches must be made real. The user asked a
  recurring review to write e2e app proposals showcasing proposed API shapes and get DX feedback on
  them (2026-09-03).
- Told that the apps remained "API targets, not runnable apps", the user asked why runnable apps
  could not be made (2026-09-05). The user asked for e2e demo apps with real data to be built
  whenever possible alongside implementation (2026-09-07).
- Names in apps are proper: no invented names such as a "public" read; the explorer's option is just
  `--relay` (2026-09-08).
- An agent proposed moving non-runnable sketches out of `examples/e2e`; the user answered that they
  must be fixed and made real (2026-09-08).
- Scenarios run commands, capture results into variables and use them for assertions; the commands
  shown were examples (2026-09-09). Idea, not settled: `=> [variable]`, or `bobPubkey = /command`
  (2026-09-09).
- Real e2e apps with a REPL that allows automation, so agents and users test real e2e across
  verticals; a recurring review builds a REPL or checks whether fava2 imposes a subpar API or makes
  apps own what the library should (2026-09-12).
- A public API with no app using it gets included in the right e2e app, not deleted (see Event
  store).
- An agent proposed rewording the `e2e-account-repl` plan to use `FavaHandle`; the user agreed
  (2026-09-24). Asked whether to start building `e2e-account-repl`'s first part, the user told the
  agent to build it all the way, not just part 1 (2026-09-24); that answered when to build, not the
  plan's scope.
- Checks in e2e scripts (2026-10-27): the user asked "would it make sense to remove /expect-failure
  and make `/expect` accept some kind of `not` argument? like `/expect not $alice = $bob`", then
  proposed "`$variable = ` (empty assignment) starts an empty block ... capturing whatever like if
  it throws an error", adding "I don't want some super complex machine ... you tell me what we
  should do". The agent chose the spellings (e2e-apps A48 to A51).
- Command meaning across e2e apps (2026-10-27): "I do not want all commands to be forced to be
  available in all e2e apps, but I do want commands to mean consistently the same thing; we
  shouldn't have the possibility of having one app defining what /event means and another
  defining it in a differetn way". Asked whether every command should live in shared `e2e-repl`
  with apps only choosing which to mount, the user answered "ok, that makes sense I think"
  (e2e-apps A52).
- Inspecting the relay pool from the REPL (2026-10-28, current conversation; exact session and UTC
  message time unavailable): "we also need a way to see the state of the relay pool and inspect
  that kind of stuff" (e2e-apps A74, relays A39).
- Configuring the routers from the REPL (2026-10-28, via the coordinating session; exact session and
  UTC message time unavailable). The user sketched "/config relays -- list current relays
  configured in any router", "/config relays indexer add purplepag.es" and "/config relays
  fallback add sometjhing.else", then asked "why not simply make it outbox.add(<relay>) so the
  repl could create the fava instance with the routers installed and empty, so I could add them
  like that?" (e2e-apps A74, routing A29).
- What an assignment shows (2026-10-27, current Codex conversation; exact session and UTC message
  time unavailable): the user corrected the output of `$e.kind = 1`, which had printed the whole
  edited event:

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

  A successful assignment shows the value assigned. This changes the earlier behavior where an
  edit printed the edited object. The field edits are replaced by fava's methods under the
  2026-10-28 entry below (e2e-apps A11, A69).
- The REPL's input language (2026-10-27, current conversation; exact session and UTC message
  times unavailable), in order:

  > so the repl line splitter is just doing some arbitrary mtching but for example if I do `/event from {` it doesn't recognize that I opened a `{` and didnt close it? is this hand rolled? shouldnt we be using something more professsioan and well supported to interprtet the repl's input? research and advice

  An agent proposed letting the splitter treat a word starting with `{` or `[` as JSON through
  `serde_json`; the user rejected it: "no, this sounds like adding more hacks...". The user
  wanted a package that gives a REPL "complete, with help, with string interpolation, with
  variables, with assignments, with multi-line inputs when an unfinished { [ " or such character
  shows up". An agent embedded Nushell's REPL; the user abandoned it: "nah, ok, I don't want
  this; I dont want to keep this nu-cli fork.... it's too much to ask, let's abandon this
  experiment". An agent then proposed writing the current syntax as a formal grammar parsed with
  `winnow`, with the parser reporting unfinished input so the terminal continues the line; the
  user answered "yes, both". Asked whether he wanted string interpolation, floated as part of the
  package he wanted, the user answered "yes, whatever is the easiest way to do robust, non-hacky
  interpolation -- if there's a crate for interpolation that we should consider, we can". Asked
  which characters continue a line, since he had named `{`, `[` and `"`, he answered "whatever is
  the normal fucking characters! yes, I didnt fucking list them all, obviously" (e2e-apps A11).
- Told that the three apps carried a `run.sh`, the user ruled: "I don't want a run.sh -- delete
  it" (2026-10-28; e2e-apps A25 and Running an app).
- The REPL as a model of fava's API (2026-10-28, Claude Code session
  `db811207-3f40-4f03-ae87-698c2e5b1d16`; exact UTC message time unavailable). Reshaping the
  REPL's objects to expose fava's public methods one to one, the user said: "we are doing this
  exercise also to model what the fava crates dsl should look like; so whatever is unconfortable
  here is feedback to improve the fava crates". Told that every app walked a subscription's relay
  requests by hand to learn whether it had caught up, the user approved making that a fava change
  (e2e-apps A66, fava-subscriptions A35, fava A23).
- The object-shaped REPL (2026-10-28, Claude Code session `db811207-3f40-4f03-ae87-698c2e5b1d16`;
  exact UTC message times unavailable), in order:
  - The user asked for a different interface: "for the repl, can we do some stuff that has a
    different dsl interface? for example we have stuff like `/close` to close a subscription;
    couldn't we have stuff that is more like `$sub1 = subscribe <filters>`,
    `$sub1.wait_until_eose(500) // waits until eose for up to 500 milliseconds`,
    `$sub1.close() // closes the subscription` I don't know, something more like the methods that
    fava internal structs expose?" The spellings are an example.
  - "how close could we get to making this repl basically like a runtime interpreted version of
    what actual fava code looks like? so for example we could have code like `let eb =
    EventBuilder::reply(some_event)`". The exercise models fava's DSL (the entry above).
  - An agent proposed keeping `/` for the REPL's own commands and writing fava's operations as
    Rust calls (`Type::function(..)`, `$value.method(..)`). The user answered: "yes, I like that,
    slash-commands are repl stuff, /expect, /inspect, etc", and floated modules: "Type::function()
    stuff could perhaps we could have like "modules" that make dsl available in the repl or
    something, for example in the repl I could do `use fava_event_builder::EventBuilder` which
    would make it possible to do `$eb = EventBuilder::new()...` and $eb would be a normal event
    builder object?"
  - An agent proposed that the app's `Fava` be the one name a session starts with; the user
    agreed: "yes, $fava as the only prebound name is ok".
  - An agent proposed deleting the field edits (`$d.kind = 1`, `$d.tags << $alice`) in favour of
    fava's methods. The user answered "yes, remove field edits -- do we need to do the assignment
    on each change or can we do `$d.kind(1); $d.tag_pubkey($alice)` without the `$d = ` on each
    line? will the repl work with chaining like `$d.kind(1).tag_pubkey($alice)` ?" Told that
    fava's builder methods take the builder by value, so chaining works and a bare `$d.kind(1)`
    prints the new builder and leaves `$d` unchanged, the user answered "yes, switch interfaces to
    whatever is rust-idiomatic".
  - An agent proposed that an app's own helpers (`/seed`, `/query open`) become a module the app
    mounts (`use relay_query_routing_explorer::seed`, then `seed(...)`); the user agreed: "yes, I
    like it! (app helpers become modules)".
  - An agent proposed that an argument convert to the parameter's Rust type (`"wss://a"` to a
    relay URL, hex, `npub` or an account to a public key, NIP-01 JSON to a filter); the user
    agreed: "yes, we don't need to make it super verbose on the repl".
  - An agent built a prototype of the REPL on the Rune scripting language; the user parked it:
    "let's park this rune experiment for now, let's stay with the exploration we were doing
    before" (e2e-apps A11, A67 to A78).
  - Later on 2026-10-28 (Claude Code session `db811207-3f40-4f03-ae87-698c2e5b1d16`; exact UTC
    message times unavailable) the user changed the REPL's own commands: "can't we remove /expect,
    /wait and that stuff in favor of a repl module so it would be expect(....) ? wouldn't that be
    cleaner? I might be wrong". The agent explained that a plain function cannot work (a wait must
    evaluate its condition again on every change of a live value, and an assertion must see both
    sides of a comparison) and proposed Rust-style macros. Asked "what do you recommend?", the
    agent recommended macros and the user answered "ok, cool". This changes "slash-commands are
    repl stuff, /expect, /inspect, etc" above: the REPL's own operations are macros, not slash
    commands. The agent's shape, which the user agreed to: `assert_eq!($sub.event_count, 2)`,
    `assert_ne!($me.pubkey, $bob.public_key)`, `assert!($e.verify().is_ok())`,
    `wait!($sub.eose() == "Received")` and `help!(EventBuilder)`; `name!(...)` takes its arguments
    as unevaluated expressions; the macros are always available without `use`, as Rust's standard
    macros are; `assert_eq!`, `assert_ne!` and `assert!` follow Rust's names and `wait!` and
    `help!` are the REPL's own; a `!` call is never a fava method; the slash built-ins are removed
    from the new language entirely (e2e-apps A11, A67, A71, A77, A79).
- The REPL's terminal (2026-10-28, Claude Code session `2fdb8c24-2155-469d-bee7-e26d60d8f42e`;
  exact UTC message times unavailable), in order:
  - The user asked: "I want the e2e repl to be able to render things that might change, like for
    example maybe a command that renders something that shows an animation and changes with
    state, kinda like a widget -- is that possible?"
  - An agent laid out options; the user chose the second and asked for a TUI library: "I want
    option 2, but not done in a shitty hacky way; can't we use a TUI renderer ala ratatui? yes,
    refactoring the current e2e app harness is allowed".
  - The user answered a further question of the agent's with "inline and option A" (e2e-apps
    A84).
  - Live widgets, same session, in order. The user wants each widget's drawing written by what
    shows it: "I do want each command writing its own drawing code." Widgets are interactive by
    keyboard, to retry a relay or stop delivery: "keyboard is enough". Live widgets sit between
    the REPL's output and its input; when one completes it prints a one-line summary into the
    output at that moment, which then scrolls with the rest: "that way it doesn't look like the
    live widget's are jumping around".
  - Selecting a widget's row: "make the thing to select widgets not "esc" but cmd+up".
    After hearing iTerm2 may take ⌘↑ (2026-10-28): "if cmd is a bad modified use a different
    one... option or hwateer".
  - An agent showed proposals for the publication widget; the user chose "I like proposal A the
    most": a card with a status badge, the event, a row per relay and a progress bar. Of a card still
    showing a relay as sending after a stop: "if I send a /publication stop $p shouldn't the widget
    be in finalized state and sending to a relay it hasn't published to be stopped?"
  - Bringing a finished widget back and taking one away: "can I do something like /toggle $p so
    that I can toggle back on rendering a finished widget?"; offered `/show` and `/hide` instead,
    the user said "go with /show and /hide". Told that the REPL's own operations had become macros,
    so these would be `show!`, the user answered "no, I like /show and /hide better than show!",
    then chose "2" of two options, the second being slash lines as instructions to the terminal's
    screen, never part of the language, which a script rejects and which nothing else uses. The
    details are e2e-apps A85. This narrows "the slash
    built-ins are removed from the new language entirely" above: the language has none, and the
    terminal has these two (e2e-apps A85).
  - Changed on 2026-11-06 (session id unavailable), which replaces `/show` and the meaning of
    `/hide` above:

    > I want fava-repl's /hide $widget to hide the widget from the status bar entirely
    >
    > /hide $x = hide it
    > /collapse $x = show it and collapse to the status bar
    > /expand $x = how it and expand the widget
    >
    > so /hide completely removes it,
    > delete the /show command

    The terminal now has `/hide`, `/collapse` and `/expand`; `/show` does not exist. Recorded in
    [e2e-apps](specs/e2e-apps.md) A121.
  - An agent offered a relay-pool card, "a live table of every relay with connected or not, the
    connection error, and its open subscriptions", and said it would invent no action beyond what
    fava already offers. The user answered: "let's do a relay pool as well as a relay-specific
    view with some more details of the relay?" (e2e-apps A86).
  - After the relay cards, the user asked: "make a widget for the subscription too" (e2e-apps
    A88).
  - A status bar of minimized widgets (2026-10-29, same REPL; exact UTC message times
    unavailable), in order:

    > I want to have a way to choose which widget shows up expanded; initially widgets should show up on the status bar, and only when they are assigned to a variable; if it's not bounded to anything just don't register it as a live widget, below the input

    > so the idea would be, when I run a command that produces a widget it should show up in the status bar like with a one liner that shows something useful, for exampel a subscription might show an indicator of its status like eose, receiving events or something like that, I dont know what the status might be, and then maybe the number of events that subscription has received, or for a relay it might be a the status of the relay and it's name, or for a relay pool the number of relays or somethign like htat

    > so basically widgets start in this minimized state, side by side, I can press some combination to go down to them to select one of them to expand or to remove from the status bar.

    An agent proposed a design. The user answered with two changes, and accepted the rest:

    > 1. don't show the var name until it's focused (to save width space) 2. use more indicators, icons, etc; instead of labels like "connected" or "eose" or "events"

    (e2e-apps A89).
- One REPL with showcases in place of separate e2e apps (2026-10-28, Claude Code session
  `db811207-3f40-4f03-ae87-698c2e5b1d16`; exact UTC message times unavailable), in order:

  > does the idea of having different e2e apps still make sense given how the repl works now?

  > couldn't we have the stuff that implements in the repl support for the different things, having its own readme? because the e2e app's point was to:
  >
  > 1. prove that the thing (i.e. event builder, subscriptions, etc etc) works
  > 2. showcase the syntax/DSL/ergonomics of the thing in a small module that contains the specific of that one feature being demonstrated with an accompanying README.md that showcased the beauty of each part in a real-world-ish way
  >
  > but now maybe we could have the fava-repl's event builder module, which gives the event builder taxonomy to the repl, in a readme for that module doing the same kind of real-world-ish illustration? like I'd imagine the stuff thart makes event builder work in the repl to not be a whole lot of code, to be fairly well organized, in its own directory, with a readme that explains the real world use of event builder?
  >
  > does this make sense or it's stupid?

  An agent then proposed `examples/fava-repl/`, one binary mounting every module, with
  `modules/<name>/{mod.rs, README.md, scripts/}`. The user answered:

  > yes, but we don't need to a one-to-one mapping of crates; i.e. replacable-updates is fine as-is

  This changes "example apps go under `examples/e2e`, one per thing an application does"
  (2026-09-03) and the separate e2e app per vertical: what is one per thing an application does
  is now a showcase of one REPL, not a separate app (e2e-apps A87).
- Mounted modules are in scope without `use` (2026-10-29, Claude Code session; exact UTC message
  times unavailable), in order:

  > can the `use` stuff be auto-loaded? like if I do $fava.scoped could that auto-load the appropriate module?

  > or perhaps all modules should be auto-loaded immediately instead?

  An agent proposed that every mounted module's items are in scope from the first line, that `use`
  is deleted because full paths already disambiguate, and that a name exported by two mounted
  modules fails only when used. The user answered:

  > yeah

  This changes the `use` of "the object-shaped REPL" (2026-10-28, above) and e2e-apps A72.
- With a single `eose()` rejected (2026-11-02, see fava-subscriptions: "I'm more and more inclined
  to think that a single eose() is not justified, as it masks things that shouldn't be masked"),
  the REPL shows what each relay said instead of one verdict. This changes the 2026-10-28 approval
  of moving the hand walk of a subscription's requests into one `eose()`.
- The user saw the REPL's `subscriptions::query(relay, direct, live_author, viewer)` (2026-11-03,
  Claude Code session; exact UTC message time unavailable) and reacted:

  > repl has a query()????

  An app function standing in for a reactive follows filter is not wanted in the REPL; it is
  deleted, e2e-apps A96.
- A filter is written as a casual literal on the REPL (2026-11-03, Claude Code session; exact UTC
  message time unavailable). Answering the two-forms reasoning of e2e-apps A95 (a `Filter` and a
  strict JSON filter), the user said:

  > no, I want to be able to casually write a json-like thing to write the filter on the repl; it
  > should support "fixing" incorrect things even like $filter = { kinds:1, authors: $myFollows } I
  > don't mind if this would be better implemented as something like $filter = json!("kinds:1,
  > authors: $myFollows") which turns $filter into the more right thing; I mean, I would prefer
  > not to have to use the macro `json!("` `")` wrapper but it's acceptable if that makes the repl
  > a lot easier to implement

  and then, of `$myFollows`: "don't hardcode $myFollows, that was just an example". The literal
  is the way to write a filter; a `$variable` in a field is whatever value it holds. This
  supersedes the two forms of A95, e2e-apps A97.

- The relay pool on the status bar, with a count per connection state (2026-11-03, Claude Code
  session; exact UTC message time unavailable). The user asked:

  > do we have any widget that shows relays in the pool? I would like it mounted to it shows in the status bar whatever relays we have in the pool and something like [connected-indicator] x [connecting-indicator] y...." and whatever other states

  An agent proposed four connection states on `Relay` (fava-relay and fava-relay-pools, above) and a
  chip counting relays per state; the user agreed:

  > yes, that's good, and update the init.fava to have that defined so it's always showing

  Of the resting state, he asked "so it means "disconnected"?" and said yes to naming it
  `Disconnected` rather than `Idle`. What holds now: `Relay::connection()` is `Disconnected`,
  `Connecting`, `Connected` or `Retrying`; the pool chip counts relays in each; the shipped
  `init.fava` binds the pool so the chip is always on the bar.

On 2026-11-04, Codex session `01a1a6bd-386e-72e0-8bba-2ddb32827aaa` (exact UTC
message time unavailable), the user asked for a small real-time REPL scenario:

> for the last stuff I was working on, where we do this replacements and whatnot; I would like to have a very simple scenario I can run on the repl that shows this in real time and shows me the all the traffic from/to we are sending to the relays; can we do that?

The ordering and callback-only requirements are quoted under Raw traffic monitoring in
fava-relay and fava-relay-pools above.

The agent supplied a shell launcher for the traffic demonstration. The user corrected the
deliverable in the same session:

> what's tools/demo-relay-traffic??? I wanted just a repl script!

> no, not the existing repl script the entrypoint! a new script for this shit bro

The requested deliverable is a new scenario script, with the ordinary REPL entrypoint kept.

The user then required the traffic display to use the REPL's widget system and remove the
unnecessary implementation (2026-11-04, same session; exact UTC message time unavailable):

> make it properly, a widget, no bullshit, no hacks, clean up the bullshit you added for no reason

On 2026-11-05, in the same Codex session (exact UTC message time unavailable), the user asked
to see compatible subscriptions merge and a reactive filter grow in that visualizer:

> is there a showcase that shows the req merging when two subs have compatible filters withing the req debounce winidow, and showing how reactive filter works when adding an item to the filter? I want to see that with the traffic visualizer

On 2026-11-08 (session id and exact UTC message time unavailable), after `close_on_eose` was
implemented, the user asked for a showcase of it in the live traffic widget:

> any showcase that demonstrates this, showing live traffic on the repl? I want one

On a showcase script for the relay pool's connection states and running it (2026-11-04; session
id and exact UTC time unavailable), the user wrote:

> dump me a fava repl script with a readme explaining it on examples/fava-repl/showcase/<slug>/ where slug is the name that showcases what the thing is / also add a readme on showcase/ that will serve as a list of the scripts with a one-liner of what they are / ideally I'd be able to run scripts with something like cargo run -p fava-repl ./examples/fava-repl/showcase/<slug>/<slug>.fava

On the module scripts (2026-11-04; session id and exact UTC time unavailable), the user wrote:

> shouldn't scripts be .fava instead of .txt ?

and, in the same session:

> move the module scripts into showcase/ too

The agent answered yes to the first. Every REPL script is a `.fava` file and lives under
`showcase/<slug>/<slug>.fava`.

An agent proposed that a REPL statement whose value is an unfinished query runs it, so a query
needs no `.get()`; the user agreed (2026-11-04; session id and exact UTC time unavailable):

> sure I guess

On the REPL's `occurrences` and `$feed.seen_on` (2026-11-04; session id and exact UTC time
unavailable), the user wrote:

> I dont want the repl to have a ton of extra shit like that

Both are removed; the REPL carries no relay-provenance reads.

On `fixture::seed`, the helper that signs an event and puts it on a relay for the showcase scripts
(2026-11-04; session id and exact UTC time unavailable), the user wrote. This changes the earlier
agreement above that an app's helpers (`seed`) become a module the app mounts:

> delete it
>
> if a script wants to create an event in this way it should use a macro like cmd!("....") and inside the command it can use `nak event ....` or any nak command to do whatever it wants

`seed` and the `fixture` module are deleted. The recorded design is A110 in
[e2e-apps](specs/e2e-apps.md).

On what the REPL prints for a method's result, of `LocalSigner::generate()` and
`.public_key()` (2026-11-05, current Codex session `01a1ac17-b5d9-7880-996c-f7500d458ead`;
exact UTC message time unavailable), the user wrote:

> if I call .public_key() it should show me the public key... not some npub nor some object!

and:

> that generate should just give me the private key generated.

After an agent said both displays were fava-repl rendering (the library returns a `PublicKey` and
a `LocalSigner`), the user wrote:

> both are wrong; fix them.
>
> what else does the repl try to be so smart at how it renders it?

This changes, for what a method result prints, the earlier request (2026-10-27, under
`/account add-signer` above) that "the result should show me npub: <npub1....> as well as
pubkey: <hex-pubkey>". It is not withdrawn for the historical `/account add-signer` command.
The user also said (2026-11-05, same session; exact UTC message time unavailable): "before
removing those faked outputs, check with digdig to make sure I didn't specifically ask for
them". The design is A111 in [e2e-apps](specs/e2e-apps.md).

On `$alice_signer.` completing with `.npub`, `.nsec`, `.private_key` and `.public_key` next to the
real `LocalSigner` methods (`public_key(`, `sign(`, `private_key_bytes(`) (2026-11-06; session id
and exact UTC message time unavailable), the user wrote:

> it shouldn't fucking invent a bunch of shit that's not in the fucking signer!

A REPL value exposes only the members its Rust type has. This changes the 2026-11-05 agent
decision (A111) that kept `npub`, `pubkey`, `private_key`, `public_key` and `nsec` as readable
text fields, and with it the 2026-10-27 request that "the result should show me npub: <npub1....>
as well as pubkey: <hex-pubkey>": no `PublicKey` or `LocalSigner` member produces an npub, nsec
or a field the Rust type lacks. A NIP-19 text comes from the real `fava_nip19` module. The design
is A123 in [e2e-apps](specs/e2e-apps.md).

On calling packaged commands from the REPL (2026-11-06; session id and exact UTC message time
unavailable), the user wrote:

> I do want to be able to call upon packaged fava commands, even when I'm interactign with the repl I might want to do something like

> commands would basically just be like inlining, like if I do

and gave this example:

```text
"hello $hello, $1"
$hello = "world"
run!("print", "bob")
$hello = "nicer bob"
$full = run!("print", "sam")
```

The user replied about the variable names a command leaves behind:

> yeah, fair enough, the example should have been something more like $__profile_signer or something like that -- that's fine

On building it, the user wrote:

> implement a version in a worktree so we can choose whether its worth it

The design is A118 in [e2e-apps](specs/e2e-apps.md).

Later the same day (exact UTC message time unavailable), after an agent had shipped the `print`
example as a bundled command, the user wrote:

> delete the run! repl "print" --- it was an example!

No `print` command ships; the examples that used it use a bundled command or one defined in a test
fixture.

On 2026-11-08, about the bundled `new-profile` command (session and exact UTC message time
unavailable), the user wrote:

> delete new-profile

No `new-profile` command ships.

On 2026-11-09 (current Codex conversation; exact UTC message time unavailable), the user wrote:

> add commands for net/{offline,online}.fava so I can do `run!("net/offline")` and later I can do `run!("net/online")`

> Existing REPL has $net.offline() / $net.online().

> This is just command convenience, no new network semantics.

On 2026-11-09 (current Codex conversation; exact UTC message time unavailable), the user wrote:

> let's change alice, bob, carol, etc to call $fava.log_in($xxx_signer)

On what lives in `fava-repl/modules/<crate>` and `fava-repl/showcase/<slug>` (2026-11-06; session
and exact UTC message time unavailable), after the module READMEs had been moved to
`showcase/stories/`, the user wrote:

> fava-repl/modules/<crate> -- as far as I understand, provides syntctic sugar on top of what fava rust provides to make interacting with the repl nicer, so for example it's where widgets live and stuff like that, and I think the idea was to have a readme on each module to show how the module provides the behavior, kinda as a way to document how an app would use that feature from an app point of view
>
> fava-repl/showcase/<slug> -- is supposed to be scripts that show a particular thing in detail, kinda like for example showing how something would do something like a subscription that changes when its filter changes automatically and stuff like that, also with an accomppannying readme that explains what the <slug> shows and some high level explanation of what's happening and how it works, so an app developer can understand a bit of how that fava feature works.
>
> I guess the idea, or the separation would be that modules/<name> implements rust code that the repl leverages and explains, with very high level, but real, code samples, how a part of fava works and how an app would provide that feature. showcase/<slug> demonstrates some internal behavior of fava, like composition, reactive subscriptions, event building, quoting, and things like that, and might explain high level how the feature works internally.

This contradicts the part of A113 that moved the module READMEs to `showcase/stories/`. The design
is A114 in [e2e-apps](specs/e2e-apps.md).

On 2026-11-11, Codex session `01a1caa4-61f8-7211-a585-e2d77603ad76` (exact UTC message time
unavailable), the user wrote:

> add an `print!` macro that allows a script to print text on the output with colors, that way a showcase can be ran in a much more interactive way explaining what's happening with nice color outputing for like "Here we will start a subscription as Alice and publish as Bob" where Alice and Bob are in a specified color.

On script display (2026-11-11, current Codex conversation; exact UTC message time and session
id unavailable), the user clarified:

> no, the // output=true or // input=true or whatever changes exactly and only that one line!

After considering a `display!` macro for script-local defaults, the user chose quiet defaults
with comment overrides only:

> why does print!() require any special handling? it should behave exactly as any other statement; it just happens to print something to stdout and return an empty value
>
> but yeah, I'm fine with going with everything-off-by-default and comments only to change what's rendered

On widget separation (2026-11-14, current Codex conversation; exact UTC message time and
session id unavailable), with a screenshot of stacked traffic and presentation widgets:

> it's impossible to differentiate which widget is which; add borders around these widgets to make it more visually clear

On 2026-11-25 (current conversation; exact UTC message time and session id unavailable), after
asking how to retrieve a kind 0 profile and whether `fava-repl` has a widget that displays a
profile, the user asked for one to be built:

> how do I retrieve a profile (a kind 0)? say for example I want to show the name of pubkey $alice

> is there a widget that displays a profile in fava-repl?

> build it

On 2026-12-02 (Antigravity session `26028064-7502-40c7-93c1-d8b3c1eb3f83`), the user asked for a
split-screen showcase mode in `fava-repl` where a top narrator drives side-by-side `fava-repl`
sessions (such as Alice and Bob chatting on a NIP-29 group), with no per-pane scrollback needed,
using native fullscreen split-screen rather than an external multiplexer, and confirmed an agent's
`pane!()` / `$alice.run()` shape:

> you know what would be cool? to be able to run a showcase in like a split screen, like imagine if you want to show two things interacting with each other in some way, like alice and bob chatting on a nip29 group and you could have two fava-repl running side by side where the showcase explains at the top what's going on and then there are two fava-repl with the inputs, and maybe a general place where the user can go "next", "next", "next" and things happen

> and if I dont need per-pane scrollback?

> I like the $alice.run() and pane!() idea

> that's a shame because the native one is honestly way cooler

Later the same day (same session), the user asked for animated character-by-character typing for
all commands run in a pane, a visible focus move to the target pane before running a command,
slash-command color coding, and slower pacing with delays for focus changes, before hitting Enter,
and before the next action:

> let's also add like a typing thing when it runs something

> for example when it runs /connect on alice, it would be cool if the /connect string was "animated" (like typed one character at a time)

> for all commands, obviously, not just /connect

> also, any chance we could color code commands, I like it how some TUIs do it when you type the command like this

> and perhaps when a command will run on bob there could show that the bob panel gets focus a few milliseconds before

> add a bit of a delay after finishing the typing before hitting enter; the animation is too quick. Kinda throughout the animation is too quick; maybe after each command it should also wait like 100ms before hitting enter, another 150ms before doing the next action (whether it is another command in the same pane, moving focus to the next pane). Moving focus should also have its own 100ms delay, otherwise its all too quick

Also on 2026-12-02 (same session), the user requested that the chat UI show each author's kind 0
profile rather than just a pubkey, and that `alice.fava` and `bob.fava` publish their kind 0
profiles directly rather than creating separate `profiles/alice.fava` and `profiles/bob.fava`
commands (extending the 2026-11-09 `alice`, `bob`, `carol` entry above):

> also, can we have both alice and bob publish their kind:0 (I thought we already had a run!() kind of thing that created the alice and the bob profiles so they would get a kind:0? if not, we should; I want, in the chat UI for the author to not just be a pubkey, it should be the author's kind:0 (properly implemented, not hacked together)

> alice.fava and bob.fava SHOULD publish their kind:0 -- there shouldnt be a profiles/alice.fava and profiles/bob.fava

On 2026-12-10, the user asked for a shared REPL command that dumps the current command inputs
and outputs as-is, with an optional file path, available in every showcase:

> add a fava-repl command /dump [file]
>
> that dumps the current command inputs and outputs (as-is) into the optionally provided file. Should always be available in all showcases and everything else

## Verification

- Judge performance at a realistic cache size: "assume 1M events in the cache or some stuff like
  that", not a thousand (2026-07-13, in the predecessor repository, during an evaluation of NMP's
  store).
- Idea, not settled: measure the outbox router's results against established algorithms such as
  NDK's, applesauce's and Welshman's (2026-07-12).
- Expected behavior is written from the intended design, "NOT what currently exists in code", before
  implementation, so agents cannot skip it and retrofit tests to whatever they built; implementers
  must not "later choose what their scenarios are" (2026-07-28). The user suggested writing the full
  scenarios now but marking them not active, and was fine with that (2026-07-28).
- Each crate's BDD covers exclusively behavior the user explicitly requested for that part of the
  system. It supplements unit tests and other checks; agents must not expand its scenarios with
  guessed or hallucinated requirements (2026-10-23).
- Later on 2026-10-23 the user clarified that BDD inclusion is decided case by case: completely
  invented behavior is excluded; explicit requests made without prompting are included. Cases in
  between are subjective, judged by which direction they lean; when the choice is unclear, ask the
  user directly.
- Asked whether the correction that deletion leaves 19 events rather than refilling to 20 belongs
  in BDD, in the context of rejecting an agent's proposed refill, the user chose "Exclude from BDD"
  (2026-10-23).
- The user described deletion authorship in both arrival orders for BDD: Alice's deletion of her
  event and Bob's event suppresses her later arrival but emits Bob's; with the opposite arrival
  order both events are first emitted, then hers is emitted as deleted (2026-10-23). The user
  requested updating the Pad, reviewing and updating relevant crate READMEs with `write-readme`,
  and binding those two selected scenarios (2026-10-24).
- An agent recommended replacing the infrastructure-only BDD smoke scenario with the real cache
  expectation that accepted events remain readable before physical writing finishes; the user
  agreed: "ok, yeah, obviously that should be real and not bullshit" (2026-10-24).
- The three relay-sharing scenarios explicitly approved on 2026-11-09 belong in `fava-relay`;
  continued delivery to Alice's `fava::Subscription` is excluded. The original request, scope
  correction and approval are recorded under fava-relay above.
- A test that asserts an old stored format can no longer be read is still backwards compatibility,
  "Positive or negative awareness are both awareness"; delete legacy handling instead (2026-07-28).
  In the predecessor the user was "in favour of the extreme _compat _legacy, deprecated gate"
  (2026-07-28); whether that gate survives the user's 2026-08-15 demands to delete CI checks is not
  settled. The store's schema check and its mismatch test are not settled either (see fava-event-store).
- No CI. The user had CI jobs, their scripts and API-surface checks deleted, not disabled: "I DONT
  WANT A SINGLE FUCKING CI FUCKING BULLSHIT TO RUN UNTIL I FUCKING SAY SO!" (2026-08-13 to
  2026-08-15). Governance checks are agents' to decide pragmatically, not the user's to review, and
  the user does not want to hear about gates (2026-08-15). The user asked whether any scripts "earn
  their keep" (2026-08-15).
- A red build does not stop work: "it's completely acceptable if master's CI is red/broken for a
  while" (2026-08-13); an agent asked to leave a failing check red on a work-in-progress branch and
  the user answered "so what, red is expected, this is a wip effort" (2026-08-24); no manual
  migration just to keep a build unbroken between steps, "be pragmatic", and code about to be
  deleted is not migrated just to keep a build green while a change lands (2026-09-14).
- For the current large architecture refactor, dependent code, features and tests are deleted
  when their surface changes rather than repaired piecemeal. The user said: "Making master compile,
  or have tests passing is EXPLICITLY not a goal until everything is finished." Logical progress is
  committed and merged to master frequently; compilation, tests and proof resume once the new work
  makes sense (2026-10-10, current conversation). This is an interim refactoring direction, not a
  withdrawal of the product's eventual proof requirements.
- Test fixtures do not go inside production code behind a feature flag (2026-08-15, as a rejection).
- Running the real app end to end against a live relay, and test data carrying no security guards,
  are in End-to-end apps (see End-to-end apps).
- Build: fava2 starts as a Bazel build (2026-09-03). In the predecessor the user asked for Bazel
  with `rules_rust` and Crate Universe as the authoritative build, Cargo manifests kept for
  metadata, and as the critical requirement that worktrees build concurrently with "one shared Bazel
  disk cache without cross-worktree artifact contamination" (2026-08-17); the point of Bazel is that
  worktrees reuse build caches instead of each using gigabytes (2026-08-25).
- On 2026-11-06, after asking "give me the proposal to clean this up properly", the user
  approved with "go for it" a proposal to make Bazel the only repository build, run, check and
  benchmark workflow; remove the Cargo command wrapper and the Cargo-specific fixture paths;
  retain Cargo manifests and lockfiles as package/dependency metadata and Cargo's internal
  dependency-resolution role; and retain legitimate consumer Cargo instructions. This completes
  the earlier choice of Bazel as authoritative rather than keeping manual Cargo app and benchmark
  commands alongside it. Codex session `01a1b02a-dfa0-71b1-b649-32cb138fd5f7`.
- Asked whether the cleanup should also replace Cargo compilation of a consumer app's native
  package inside `fava-cli swift`, the user chose "Keep consumer-app packaging; clean repository
  workflow" (2026-11-06 10:23 UTC, same Codex session). The existing consumer Cargo-package input
  and compilation remain; the repository workflow is consolidated around Bazel.
- A measurement recorded without its conditions "is probably either completely useless or actively
  harmful" (2026-08-19). The user asked
  for a report pad whose performance section says what makes sense to measure under load and why,
  and, for what was already measured, the results and how it was measured (2026-09-15).
- Public symbol list: the user first asked for a script listing every public symbol in each crate's
  README, CI gated (2026-08-24), because agents keep adding things nobody needs, and a flat list of
  every public item was better for spotting problems (2026-08-24). On 2026-08-30 the user had that
  checker and the README symbol lists removed from every README, and on 2026-09-02 asked for its
  tool to be deleted. For fava2 the user asked for Symbol Gate: "a list of public symbols and be
  able to sign acceptance of them", "no limits in terms of CI and stuff like that" (2026-09-06).
  That Symbol Gate request holds now.
- Name approval, in order: the user asked that every vocabulary entry carry a signature from the
  user's pubkey so agents cannot fake approval (2026-08-23, in the predecessor Fava), for every
  name, answering an agent's proposal to sign only concepts, because names are the best signal that
  something is wrong (2026-08-25); then "stop bothering me with the symbol signing -- merge without
  the approval" (2026-08-26); "No need to wait on symbol gate to merge. I’ll do that when I get to
  it" (2026-08-31); "no need for the symbols to be signed yet" (2026-09-02); then Symbol Gate for
  fava2 (2026-09-06, above). What holds now: the user signs names when getting to it, and unsigned
  names do not hold up a merge.
- Falsifier test workspaces: the user first had them deleted and restated that in a goal
  (2026-08-27), then reversed that and had the deletion reverted the same day, then said "I just
  don't need/want any of those tools" (2026-09-02). That holds now.
- The user had a flaky timing test fixed (2026-08-30). A test using something is no reason to keep
  it (2026-09-02, 2026-09-11). Current tests have no bearing on what is right (see Product).
- Each experiment gets a README with its rationale, success/failure criteria and evaluation metrics
  (2026-09-04); an agent proposed a shared discipline for three experiments and the user left the
  layout to it ("your call"). Then build and test real infrastructure and real things, "Slowly and
  carefully and methodically" (2026-09-04).
- README code samples are real code, not hallucinated, that works when the setup is added
  (2026-09-06); at least 90% of the public interfaces have documentation with examples (2026-09-06).
- Stress test the API so it does not hide large performance costs (2026-09-07); an agent proposed
  starting with snapshot copying, shared-query fan-out and pending-item matching, with results
  allowed to change the API; the user agreed and had it planned and built. Store write speed is a
  bottleneck assessed on its own, independent of the API shape (2026-09-07).
- Deadlines and kept output belong in the tests and tooling, not in agent-side wrapper scripts: "how
  about fucking improving the tooling instead of working around limitations" (2026-09-09).
- The user asked whether matching incoming events had been stress tested with real data
  (2026-09-11); the matching algorithm and the main performance measure are in fava-events.
- Benchmark data: an agent said a real ~1M-event relay dump could only come from the user; the user
  answered to sign a million events with fava using real payloads, or fetch real samples from Damus
  and Primal relays (2026-09-11). On 2026-12-02 the user asked "event-smples can be deletd then?"
  and approved the tooling's removal with "do it".
- The user asked "and maybe we can move the bench to ./benchmarks/... or something rust idiomatic
  like that?" (2026-12-02) and approved the move with "do it" (2026-12-03, same Codex session).
- "I want the core crates (fava, subsc, publications, observ..., etc, etc) to have this stuff"
  (2026-10-18, current conversation). `fava-subscriptions` ("subsc") is named explicitly.
- "I want the latest rust and the latest of all my dependencies" (2026-10-27, current
  conversation). The repository builds on the latest stable Rust and every dependency is on its
  latest release, with no `=` pins that only freeze old versions.
- On 2026-11-06 (Claude Code session `9417d933-227f-4a70-a9e7-fac540112da7`; exact UTC times
  unavailable), about the feed of `examples/fava-repl/showcase/feed-hashtags/feed-hashtags.fava`
  writing kind 1 REQs whose `#t` set shrank against wss://relay.damus.io ("#1"):

  > would be good to first replicate the issue observerd in #1 and then fix it via a BDD script?

  > maybe we try to reproduce it via code instead of replaying the traffic then; can we put in a mock websocket transport that behaves like what we want?

  > we should build a proper websocket transport mock that allows us to control it, and probably migrate fava-feed's test to it?

- On 2026-12-02, about the shared launcher for local test servers: “having that in
  examples/e2e-support, at the very least, feels very out of place”.

## Swift bindings

- On 2026-11-24, after discussing a NIP-29 app, the user asked: "build and run and debug an iphone
  app that proves this works, run it in the simulator, test it, interact with it via nak. Provision a
  test relay in like my kind2 server for example. No excuses. $impeccable" and "I want a full report
  of everthing that was tested, results of the test, etc."

Entries dated before 2026-09-03 were said about NMP or fava v1; they apply to fava2's Swift side
because the 2026-11-06 request asks for them to be read and followed.

- On 2026-11-06 the user asked: "make the swift bindings using ffi or uniffi or whatever is called,
  use digdig to read my preferences in terms of behavior of how I expected nmp / fava to behave in
  terms of makign iOS apps that are powered by it. Design, architect, no hacks, no bullshit, and
  make an ios app that showcases that things work", and: "ensure we don't end up repeating mistakes
  done in previous attempts of building this stuff -- ensure we don't end up with a ton of
  duplicated code that was supposed to be in rust to be duplicated in swift, and that performance
  is correct, etc, etc".
- Binding technology: the user asked whether JSON hurts and "why not binary?", then "how about
  UniFFI?" and "and flatbuffers?" (2026-05-26); asked to replace the JSON lane with FlatBuffers
  entirely, with no debug fallback (2026-05-26); to remove the FlatBuffers verifier, "why verify
  what we just created?" (2026-06-13); "why isn't it UniFFI for everything? shouldn't iit be?" and
  "we already decided on going with the uniffi universal approach" (2026-06-29); to abandon the C
  ABI "in favour of uniffi-support" (2026-07-02); and asked "why is there json being decoded? we
  are supposed to use flatbuffers for passing things through the ffi" (2026-07-10).
- No polling: "I HATE polling" (2026-05-17); polling from Swift "is completely cheating … that
  would be business logic that all other apps need to replicate" (2026-05-19); "why does this need
  to happen in ticks? why can't this architecture be event-driven?" (2026-05-17).
- The UI drives demand: "its the UI the one that its saying "I want to render a pubkey's kind:0
  data"" and "the placeholder should be the user's shortened npub" (2026-05-28); "the components
  handle reactivity themselves and the app doesn't need to worry about it … in whatever fashion
  makes sense for that specific platform" (2026-05-28); "why does the app need to bridge this?"
  (2026-06-27); rendering a pubkey loads its kind 0 from the indexers and the pubkey's relays, and
  the presentation layer asking for the name "should trigger the whole flow" (2026-05-25); no
  spinner, show the pubkey until the kind 0 arrives (2026-05-25).
- No Swift cache: the user floated a frontend TTL cache for avatar and name components
  (2026-05-17), then said "no fallbacks, no hacks, no workarounds, no warming up of cache, no
  cheating!" (2026-05-28).
- Logic in Rust: "shouldn't all that logic be rust-owned exclusively? the swift side is supposed to
  be in charge of buttons" (2026-05-19); "chirp is supposed to have no fucking logic" (2026-05-19);
  "there should be a simple "follow" action from nmp itself; the button mustn't own the logic"
  (2026-07-13); how a pubkey is abbreviated is "the apps' call to make" (2026-05-25); "an app
  shouldn't need to buy a whole way of architecting itself" (2026-07-10).
- Performance: scrolling "insanely slow" (2026-05-20); "O(changed-projections) is, at the very
  least, the minimum acceptable improvement (I would think delta-based even per-project might still
  be desirable" (2026-06-13); "why aren't deltas being passed through; why is it decoding the full
  library on every tick? … on the main thread or on any fucking thread" (2026-07-10); "if an app is
  built with this architecture that goes through thousands of events swiping up and down, is the
  app performant?" (2026-05-17); stress test on the iOS simulator, "performance is demonstratibly
  good and has been measured" (2026-05-17).
- Features and build: Swift apps "get to dictate what features" they use (2026-08-11), without
  "50^50 combinations" (2026-08-11); "let's not require python", "let's make the first-class nmp
  cli (in rust)" (2026-08-12); a third-party capability ships by rebuilding the app's native
  library, with no runtime plugins and no Swift callbacks carrying protocol logic: "ah ok, yes,
  that's correct then", answering an agent (2026-08-14).
- Swift API: avoid "having to pass `engine = nmp` around all the time" (2026-08-12); a list of
  relays is a plain array, not "an array with extra steps" (2026-08-12); no internal jargon such as
  "FollowingSnapshot" (2026-08-13).
- Keys: "what I don't want is to have to fucking login every time I open an NMP app" (2026-05-20);
  "podcast keys are to be stored just in that file... that's it. no keychain shit." (2026-06-03).
- Look: "the typical native controls with semantics names, no hardcoded colors or styles"
  (2026-05-19).
- The showcase proves the architecture with no shortcuts (2026-05-17); "there should be NO
  synthetic data! ALL that is acceptable is for an ACTUAL nostr event to be ACTUALLY signed"
  (2026-05-28); real components, real data, real relays, "only two indexer relays purplepag.es and
  relay.primal.net", real hardcoded bech32 entities (2026-07-12); the agent seeds the app and
  iterates on the simulator itself (2026-07-10), driving it with Xcode tooling (2026-05-25).
- Where an app lives: "apps/app-name/{ios,android,desktop,tui,web} and the core and other assisting
  crates should be in apps/app-name/crates" (2026-05-29); on 2026-06-28 he moved the app out of the
  library repository.
- On 2026-11-06 an agent asked three design questions, each with options; the user answered:
  - FlatBuffers payloads or UniFFI handles read field by field: "Handles".
  - Where each crate's Swift projection lives (always compiled in the crate, a Cargo feature per
    crate, or one crate projecting all): "Cargo feature per crate".
  - Feed lists to Swift as snapshots or deltas: "Deltas now".
- On 2026-12-06, an agent asked whether to include Swift/UniFFI bindings for
  `fava-simple-groups`'s per-relay state reads (`metadata`, `admins`, `members`) and reactive
  subscription lifecycle/progress visibility (decision 4 under Protocols); the user agreed:

  > 4. include

  Current conversation (2026-12-06); exact session identifier and UTC message time unavailable.

## Miscellaneous

Entries dated before 2026-09-03 were said in the predecessor repositories (NMP, Fava) and are kept
as directions on how agents work with the user.

### Asking and deciding

> nothing can continue just because of a single decision about a specific one little cache thing? seriously? NOTHING else can proceed????!

2026-10-14, current conversation. One unresolved local cache decision does not halt independent authorized work.

> how the fuck could I possibly make a decision when for most of those there's literally a couple of fucking words referring to some obsucre shit I have no idea what it means? each fucking decision needs to have the stuff I need to make a fucking decision

2026-10-14, current conversation; exact UTC time and session attribution unavailable.

- Lean on what the user already settled over asking "10000 questions"; ask through spoken
  (text-to-speech) messages when a question needs the user (2026-07-14).
- Never ask the user to decide something without its context: "you give me zero context and you tell
  me that I have to decide?" (2026-07-27, again 2026-08-24). Questions are asked clearly, with
  examples (2026-07-28).
- Do not ask whether to merge finished work: "just fucking merge! don't even ask" (2026-07-27).
  Agents run commands themselves, not the user (2026-08-12).
- A brainstorming request is not a request to implement: the user asked for two draft guides to
  discuss and the agent opened pull requests (2026-08-12).
- Agents hold and defend their own view instead of agreeing with whatever the user says (2026-08-12;
  in fava2 2026-09-06 and 2026-09-15), and say when the user's idea is bad or a better approach
  exists (2026-08-24).
- Agents do not send subagents to change things before the design has converged with the user's
  buy-in (2026-08-17).
- Mechanical questions are the agent's to decide: "stop asking mechanical stupid questions that YOU
  should decide" (2026-08-17); the user is not the one to order work (2026-08-17); "I don't give two
  fucks! do it in whatever is the right order" (2026-09-23).
- Ask the user only about features to support, with the minimal design (2026-08-18); asking before
  adding safety machinery is in Product.
- The user's questions ("what is this?") are real questions: an agent checks them, for instance
  whether something is idiomatic Rust, and explains (2026-08-24; in fava2 2026-09-10).
- Architecture questions the user cannot answer are researched by a subagent and answered with the
  agent's guidance, not put to the user (2026-08-24).
- Never stall on "authority": send an agent to sort out and commit (2026-08-28).
- A new architectural boundary requires explicit checking with the user; an agent created a new
  crate from a small naming request without asking (2026-08-29). The user asked for the general
  rule, not one fitted to that example.
- When the user casually asks for something that adds complexity elsewhere, say what it costs before
  building it; otherwise advise and keep the design simple (2026-09-10).
- Subjective questions that earlier decisions cannot answer go on the pad with context, no jargon,
  examples and a code sample or two; everything else: "Make the call." (2026-09-12).
- Continue without stopping midway or asking permission before investigating (2026-09-23). Obvious
  questions need no human attention; everything the user said to delete is deleted (2026-09-23).

### Reporting and explaining

- Spoken high-level updates through text-to-speech (from 2026-07-11); one goal objective asked for
  hourly 60 to 90 second updates that assume the listener does not know issue numbers (2026-07-23).
  Too high level is also wrong: "explain the recommendations" (2026-07-15).
- Skimmable parts first, expanded explanation below (2026-08-13); "avoid internal NMP jargon in the
  skimmable parts, its ok to use nostr jargon though"; the expanded parts may use internal names but
  define each "in one or two sentences" (2026-08-13).
- Explain in English, not internal jargon (2026-08-14, repeated through 2026-09-23); no change slug
  names without saying what they are (2026-09-23, 2026-09-24).
- A status update covers the product work that matters, not process or governance (2026-08-15).
- Status reports: understandable without internal names, skimmable, record assumptions and their
  rationale; keep a high-level map of every crate touched since the user last reset it, so
  architectural drift shows; not a changelog, only what is relevant (decisions, fixes, what works,
  what is in flight, what blocks); every word earns its keep (2026-08-16). The report reflects the
  current state on every update rather than being compressed every few runs, and keeps the log of
  decisions and their rationale (2026-08-16). It is updated whenever something relevant happens; a
  30-minute timer only reminds (2026-08-16).
- No apologies, always context, always say what to do (2026-08-17); every answer carries the entire
  context needed to understand it (2026-08-17); report what changes the user's action or waits on
  the user, not findings that change nothing or the agent's own edits and mistakes (2026-08-17).
- Announce by voice (`say`) when work is done and ready to read (2026-08-17, 2026-08-18).
- Be specific, use real concepts, no analogies (2026-08-17).
- Words the user does not want: "load bearing", "invariant"; speak in simpler terms (2026-08-17).
- The laconic rules in the user's `~/.claude/CLAUDE.md` apply (2026-08-19, 2026-08-30); a reminder
  to use laconic mode at every turn end (2026-08-30). On 2026-09-01, answers still padded ("1000
  words for what could have been said in a single sentence"), the user asked for the fix in the
  harness or system prompt, not for the user to remind the agent when it drifts.
- Do not talk about tests when the subject is design (2026-08-29, 2026-08-31).
- Do not hide defects in a list inside a sentence (2026-09-15).
- Use code samples whenever possible; a brief pad per thing explored (2026-09-17).

### Checking before claiming

- After the event-flow implementation was reported complete while example/build cleanup remained,
  the user challenged the claim: "and why didnt you fucking finish it you moron?" They also
  rejected calling the broken examples legacy: "\"legacy\"? what the fuck is legacy; never any
  backwards compatib ility!" (2026-10-18, Codex session
  `01a14395-48ee-7860-adb6-e985684bd03c`; exact UTC time unavailable). These corrections concern
  finishing the authorized work and preserving the no-compatibility rule; they do not select an
  example migration or removal mechanism.
- Check what documentation claims instead of trusting it (2026-07-14); read the code, not only
  issues that may be stale (2026-08-12, 2026-08-15).
- Claims about repository state are true: a file "removed" was still on the branch that was never
  merged (2026-08-13).
- Check whether something was already decided and recorded before presenting it again (2026-08-14);
  validate before presenting anything already documented or built, and fix the process rather than
  "trying harder" (2026-08-17).
- Documents are read, not grepped, to avoid partly hallucinated content; the user was tired of
  re-explaining after claims made without reading the code or documentation (2026-08-18).
- README code samples must be real, not hallucinated (see Verification).

### Delegation and agents

- Agents are skeptical and grounded and need strong arguments before following an idea (2026-07-12).
- The session the user talks to only orchestrates; subagents do the work (2026-07-26, 2026-07-28,
  2026-08-24, 2026-09-09); use subagents in parallel whenever possible (2026-08-12, repeated to
  2026-09-19). Protect the context window and always delegate; take over stalled work after 45
  minutes (2026-08-13).
- An agent's own brief-writing rules said to ask a premise rather than state it, and to name the
  command that would check it; the user called the first "correct" and the second "wrong": ask, "but
  not mandate what's the way to answer" (2026-08-14); apply delegate-minimal (2026-08-24); a brief
  states the question, the goal and the current approach (2026-08-25); tell the agent what, never
  how (2026-08-31); do not use the prompt-optimizer skill (2026-08-25, in fava2 2026-09-04); pass
  the user's instructions for a delegate as the user said them (2026-09-15).
- Sonnet for coding and searching, Opus for thinking (2026-08-15); a fast model did poorly on a
  judgment task (2026-08-24).
- Never conduct research yourself (2026-08-31). "fix x" means delegate it and track it; before
  ending a turn ask "what would pablo say?" and act when reasonably confident: "ask for forgiveness,
  not permission" (2026-08-31). Idea, not settled: a written delegation procedure in the agent's
  system prompt (2026-08-31).
- Steer the agent that already has the context instead of starting a new one (2026-08-31).
- A session told not to write code only delegates and merges, asks no questions, and gets second
  opinions from strong models (2026-09-02).
- Scope a multi-agent workflow to one thing first and show results early (2026-09-03).
- Channel messages are terse, bullet points for several things, tag or reply only when needed,
  otherwise ACK (2026-08-13).
- Wait to be woken when an agent finishes instead of polling (2026-09-19).

### Reviews

- Review deeply and fix leaked bad design properly and completely (2026-07-26).
- Proposals are reviewed by an Opus subagent through the cohesive and simplify lenses (2026-08-17);
  a 30-minute loop reviews whether work is sound and simple, not self-justified YAGNI (2026-08-18).
- Agents validate their own proposals before the user sees them; the user should not have to catch
  the errors (2026-09-14).
- Code is reviewed by an agent, not the user: no bike-shedding, follows the intended design,
  pragmatic, SRP and YAGNI (2026-09-23).

### Loops and the loose-ends pad

- A watcher stays silent unless work goes seriously wrong, checks its thinking with an Opus subagent
  before acting, and does not over-index on ceremony (2026-08-13); a red build is acceptable (see
  Verification).
- Hourly clean-up of abandoned work and temporary files (2026-08-25); close idle agents (2026-08-25,
  2026-08-28, 2026-09-01).
- Periodic checks that work moves forward when completion notices do not arrive: every 20 minutes
  (2026-08-28), every 30 minutes (2026-08-30).
- Items are removed from a pad once merged; a pad whose items are addressed is empty (2026-08-30).
- A 30-minute loop kept refining the architecture pad (2026-09-03).
- A list of every unsettled topic with context and the user's quotes (2026-09-11); a three-hourly
  loop keeps a loose-ends pad of what is in flight and removes what lands (2026-09-12); an hourly
  anti-stall loop, full autonomy, an Opus review of every design decision primed with the user's
  directives, and two-hourly loops on client-library capabilities and on the developer experience of
  real e2e apps (2026-09-12); the pad is reachable over ngrok with no authentication (2026-09-12);
  only the pad is kept, not a separate web page (2026-09-12); the pad is `fava2/loose-ends`
  (2026-09-14).

### Landing work

- No huge pull request of unrelated fixes (2026-07-26); do not let a pull request grow, land it and
  fix in a follow-up, "land IT EVEN if there's something to fIx!" (2026-08-13); land first, fix
  afterwards (2026-07-29).
- Clean up worktrees that are no longer needed (2026-07-27); the end state of cleanup is no
  worktrees, with work worth resuming kept as draft pull requests (2026-08-17); merged or replaced
  branches, local and remote, are cleaned too, without losing work still to finish (2026-08-17);
  that day's documentation cleanups were new commits, not a history rewrite (2026-08-17).
- Merging, in order: the user asked for two pull requests to be left unmerged but ready (2026-08-13
  06:18); three hours later, "if they are ready fucking merge!". Ready work is merged.
- Pull request size, in order: small, contained pull requests that each do one thing (2026-08-13);
  the user then asked whether agents were overfitting that and should be more ambitious
  (2026-08-14); on 2026-08-19, "you are trying to do too many PRs -- start scoping PRs more broadly;
  particularly for deleting things". The last holds.
- Work is useful only once committed and merged, not sitting in a worktree (2026-08-24); "anytihng
  you don't merge to main is not finished" (2026-08-28); unmerged work that accumulates is less and
  less likely to ever merge (2026-08-25).
- "commit all that works" (2026-08-24); a red build does not stop work (see Verification).
- Work happens in a worktree and never switches the shared checkout to another branch (2026-08-24,
  2026-08-29, 2026-08-30, in fava2 2026-09-14).
- An agent asked how Mosaico should pin fava2, which has no git remote (push fava2 to a remote,
  vendor it, keep the local path, or publish its crates); the user chose "Keep the local path for
  now" (2026-09-05).
- Committing and pushing, in order: an agent claimed a rule forbade commits; the user: "I never said
  that!" (2026-08-25); "you can always push -- remove that annoying restriction" (2026-08-25);
  committing and merging is the agent's job, "if fucking shit is not committed/merged its on fucking
  you to do it!" (2026-09-09).
- "just in case" is pollution: keep nothing without a reason, and finish and merge what has one
  (2026-08-26).
- Minimal changes that land; do not widen scope because the user used a wrong name (2026-09-17); do
  not let bureaucracy stop work, "I DEMAND COMPLETE FUCKING EXECUTION" (2026-09-19).

### Architecture and implementation

- The conventions document should say there are no external consumers and that clean architecture is
  the absolute priority (2026-07-28); hacks, exceptions and backwards compatibility are in Product.
- Remove surface: agent-invented generators, scripts and CI jobs go (2026-08-13); indirections and
  abstractions must earn their keep (see Product).
- "in general don't preemptively generate type abstractions unless something actually needs it or
  its very clear that something will need it" (2026-10-10, current conversation). The user asked
  whether `Intake`, `FeedConsumer` and `Report` were real implemented roles or premature
  abstractions; posing that question does not approve those names, types or their placement.
- No dogmatism or needless bureaucracy: no issue for a one-file fix (2026-08-13); rules and
  conventions in the repository are agent-written and suspect, even when committed by the user
  (2026-08-19); governance is the agent's to make pragmatic (see Verification).
- Handling for edge cases that would never happen is unnecessary (2026-08-15, a review request).
- Remove dead code, always, without asking (2026-08-29).
- Read the predecessor codebases for intent, with skepticism, since they failed; compare how other
  Nostr libraries handle the same thing (2026-09-03).
- Defend natural idioms and gather high-level guidance for an unfamiliar technology (2026-09-03);
  for fava2, Rust (2026-09-03).
- Edit files with the editing tool, not Python (2026-08-17, 2026-08-19); fixing tooling instead of
  working around it is in Verification.

### How the user's words are read

- Agents invented requirements in issue trackers beyond what the user said (2026-08-15).
- Examples are examples: extrapolate from them (2026-08-19, 2026-08-23); examples and code sketches
  the user gives are illustrations, not settled API ("just pseudocode", "not to be taken literally",
  "wild ideas", 2026-08-19 to 2026-09-10); a design sketch is checked against the code, not followed
  blindly (2026-09-03); the user points in a direction, "not to be taken literal" (2026-09-09); a
  new direction does not drop the user's earlier instructions (2026-09-09).
- A rule the user never stated is not the user's rule (2026-09-24, about shutdown).

### Names

- The user required actual names consistently everywhere:

  > well fucking fix the naming FUCKING EVERYWHERE YOU FUCKING PIECE OF SHIT -- things should be referred to by their actual fucking name consistently!!!!

  2026-10-20, Codex session `01a158ac-9f41-7da3-9148-3f5aa89e5406`; exact UTC
  message time unavailable. This extends the earlier crate-name correction beyond README prose.
  Refer to crates by their actual names throughout documentation, explanations and agent work;
  preserve actual Rust identifiers and verbatim user quotations.

- The signing of names and Symbol Gate, and what holds now (see Verification); what names should be
  (see Product).

### Documentation and the record of the user's words

- The user required broad explanations of how a subject works in READMEs and in the writing skill:

  > ok, update it; and do add the high level explanation of how the internal works to have a very broad understanding -- and update the skill to include this type of explanation

  2026-10-20, Codex session `01a158ac-9f41-7da3-9148-3f5aa89e5406`; exact UTC
  message time unavailable. This authorizes the fava-events README update and the corresponding
  write-readme skill update.

- Record the user's exact words, "Typos and all" (2026-07-13); miss nothing the user taught
  (2026-07-13); keep no document describing an old architecture (2026-07-25).
- A behavior document in plain English, the behavior first; its architecture part is volatile
  (2026-08-13, said of one document); documents for agents save tokens rather than read as prose
  (2026-08-13); a handoff records the mental model and corrections, not a to-do list (2026-08-17).
- Everything the user says is written somewhere durable and committed (2026-08-17); decisions that
  converge are recorded, generalized by research, and applied across the codebase (2026-08-24);
  capturing results in pads is the orchestrator's job (2026-08-24); a pad records what has been
  converged on (2026-09-09).
- A spec states the target design, not a changelog or narration; history goes in notes and open
  questions in comments (2026-08-18); a requirements document holds no process commentary
  (2026-08-19); requirements are behavior, not implementation shape (2026-08-19); a spec does not
  carry current implementation decisions (2026-09-03).
- A proposal is written from each crate's point of view, not organized by cross-cutting scenario:
  "Why don't you write the proposal from the point of view of the different crates, what they
  know, what they do, what state they own, what they listen to and how they react" (2026-10-10). It
  stays strict about external, inter-crate facts: "the proposal needs to be very strict on
  explaining what each of these crates owns, what it does, what it cares about in terms of
  external state transitions, inter-crate communication, public interfaces each crate does
  provide, what each crate consumes of other crates' public interfaces" (same date), deferring a
  crate's own local algorithms, flags and corner cases — the example given, fava-events' internal
  "matcher" — to that crate's own design once its contract is settled; a proposal does not need
  "100% of the … details and nuance of how crate x behaves under condition y", only enough to
  "nail down the overall architecture" and start work on each component (same date). Answering a
  proposal question from what currently exists is rejected: "how on … earth is that relevant to
  what NEEDS to exist in the proposal" (same date). This is about how a proposal is described, not
  approval of any proposal's content.
- A proposal's crate sections are positive and compact, not a catalogue of what the crate is not,
  and carry no preamble about the document itself: "there's so much … preamble, so much
  descriptions of what things are not … there are entire paragraphs and sentences in the different
  sections describing things the crate is NOT … does that mean that if fava-publications does NOT
  say it is NOT a dinosaur that fava-publications IS a dinosaur?" (2026-10-10). Fixing only the
  passages pointed at is not the ask: "you will probably just overfit and literally remove the few
  couple things I pointed at … instead of producing a document that actually clearly focuses on
  describing the architecture properly without … bullshit that you just keep parroting" (same
  date). A proposal also covers only the crates the change affects, not every crate in the system:
  "you even included ALL the … crates instead of focusing on … the crates we're working with in
  this … architecture …!! … if nothing we discussed affects fava-transport-websocket, for …
  example, why on … earth are you including it on this proposal" (same date).
- A proposal actually proposes the relevant public interfaces, not only ownership prose or method
  names: "I want the … proposal to include the public interfaces of the relevant crates; the …
  one you had showed me before didn't include them -- make sure the one you propose actually
  PROPOSES what the public interfaces would be like; doesn't need to be absolutely exhaustive but
  it should give me a good sense of whether it's heading in the right direction" (2026-10-10). This
  is writing guidance for a proposal's contents, not approval of any API or runtime change.
- Descriptions of public symbols are laconic and do not restate what the surrounding context already
  says (2026-08-24). Rules for agents are written in laconic mode (2026-08-24); rules that can be
  enforced are enforced by the system, and agent rules cover only judgment (2026-08-26); the
  repository's agent rules must forbid invented security guardrails, test data being test data
  (2026-08-29).
- Where design is recorded, in order: Idea, not settled at the time: OpenSpec to persist design
  conclusions (2026-08-24, in the predecessor Fava); for fava2, a single product specification file,
  built iteratively (2026-09-03), mined from the predecessors' transcripts with the user's direct
  quotes, typos included (2026-09-03); no flowery prose (2026-09-03); an architecture pad
  (2026-09-03); OpenSpec approved (2026-09-04); architecture documents committed to master
  (2026-09-09); OpenSpec changes grew and nothing was built, so what is known is implemented right
  away (2026-09-14); new changes are independent and minimal (2026-09-17); a tracked item is done
  only when reported on the pad, decided by the user, proposed by a subagent, checked not to exceed
  what the user agreed, implemented, checked for debt and compatibility code, committed to master,
  and cleaned up (2026-09-17). On 2026-09-24 the user asked fava2 to store and produce specs exactly
  as DigDig does, with each spec written by a dedicated agent and its provenance rechecked. That
  message does not mention OpenSpec, which the user had used daily until then. The later selection
  below changes that workflow.

  In the current Codex conversation, the native + loose-ends workflow brief r29 presented options
  for how fava2 records material product changes. The user selected:

  > about openspec: option A

  2026-10-14, current Codex conversation; exact UTC time and session attribution unavailable.
  Option A was direct review in the owning area spec before or with code, while this ledger keeps
  the user's words. The reply retires the separate proposal, delta, sync and archive workflow.

- The user asked for a README per crate, written in plain language with no jargon, that explains
  in detail what the crate owns as state, what changing state it exposes so other crates can react
  to it, what external state it observes that other crates own, and its public APIs; a README
  describes the agreed target for the crate, not only what exists today, and says plainly when
  something is pending; each README is to be written by a subagent and then reviewed so nothing in
  it is hallucinated; the user asked to do one crate first and review it together before the rest:

  > I wanted to create a readme on each one of the crates explaining In detail, but with no jargon,
  > what it create owns in terms of state, what state internal state, it exposes and in what way
  > And by expose, I mean that it exposes so that other crates can react to changes on the state
  > that is managed by that individual crate. As well as the opposite What external state each
  > observes from state that is managed by other crates. As well as public APIs and stuff like
  > that. I want each one of these readmies to be creative by a sub agent and then I want each
  > rhythm... All the rhythm is to be reviewed, to make sure that nothing nothing was hallucinated.
  > The readme doesn't need to be about what currently is there, but rather what the goal of what We
  > want to see in each one of these crates. If something has not been implemented yet, because it's
  > pending or something like that, We can mention that on the read me but we want to make sure that
  > the read me describes precisely what each re... Each crate will be once we're done. Just to make
  > sure that we are on the same page, let's choose one of the and let's go over the creation of the
  > README. So let's pick one of the crates create the rhythm.me, and let me know when it's done so
  > I can provide feedback.

  2026-10-15 13:23, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2`. Quoted verbatim, including
  the message's own transcription errors ("rhythm" for "readme", "create" for "crate").

- The user rejected the first `fava-events` README's prose outright: it read as point-by-point
  replies to the request above, reused that request's own wording for section headings, narrated
  non-scope items in full sentences instead of listing them, and wrote the public API as prose:

  > the wording is very annoying; it doesn't read like a normal README, it reads like literal
  > replies to the things I said, to the point where it's organized in sections that not only are
  > structured overfitting to the list of things I mentioned that the readme should include, it
  > even basically copies the way I said it should include for the titles!
  >
  > also, there are notes that are like "A few things that could look like gaps are deliberate
  > boundaries instead:
  >   signature and id verification are the job of whoever hands..." ----- things like this are
  > fucking stupid notes. Just add things that are not in scope, it doesn't need to repeat in super
  > long sentences every single thing in this fucking narration form. That could just have been a
  > bullet point item in the list of things the crate doesnt own like "* Event verification"
  >
  > The whole fucking readme reads more like a tolkien book than a fucking readme of a fucking
  > crate!
  >
  > Even the API exposed is in narration form!!! Have you ever seen a fucking readme define its
  > fucking public API as a fucking story?!

  Current conversation; exact message time and session are not established.

- The user asked for topical, cross-crate internals guides, and first wants a proposed list of
  them, not guides written yet:

  > also, work in a similar manner to create documentation explaining the internals throughout
  > different topical guides in docs/internals/<guide>.md that explaining from different level of
  > high-level view and lower-level views how these stuff will work once everything lands; the
  > idea for these guides is to cover different things on how things that are core to fava work
  > cross-crate, i.e. when we want to explain how crates work together. To make sure we are on the
  > same page, give me a list of proposed guides you would write to cover the stuff we are
  > re-architecting in this session. Include the title and a very brief description. These guides
  > should include everything useful to explain, without relaying on internal jargon, including
  > code samples/examples/diagrams/flow-charts and any other useful artifact to illustrate how
  > things work.

  Current conversation; exact message time and session are not established.

- Answering the proposed guide list above, the user narrowed what belongs in a guide, added a
  guide, renamed one, and authorized writing and reviewing the first:

  > 1. no need for guides on stuff like json, sqlite and things like that that are exclusive
  > concerns of a single crate; how cache works conceptually, how events that want to be published
  > are stored, all that is fair game, but how any particular implementation like sqlite, json;
  > not useful.
  > 2. we must have a guide on "offline-first" and how that works; even if it's a more higher-level
  > idea.
  > 3. "Choosing relays" guide should be called "Routing"
  >
  > track this work and get the first one written+reviewed. It must be exhaustive, absolutely
  > accurate (accurate = what will be, not necessarily what it is now), no hallucinations allowed.
  > Work with agents to first write an outline where each section lists the core idea to cover in
  > it and, when relevant, supporting artifacts/material that'd be used.

  Current conversation; exact message time and session are not established. A guide covers a
  concept shared across crates (cache behavior, how events meant for publishing are stored), never
  one crate's own backend (SQLite, JSON). "Offline-first" is added to the guide set as its own
  guide. The "Choosing relays" guide is renamed "Routing". The first guide is to be tracked,
  written as an outline first, reviewed, then written in full and reviewed again.

- The user asked for fuller coverage of the merged pilot README — every public item explained with
  usage examples, not just named — and authorized the remaining crates' READMEs once `fava-events`
  is corrected, without a further gate. This is a coverage demand, not an approval of the pilot's
  style:

  > the fava-events readme still needs work; any and all public functions, methods, APIs, tokio
  > channels, etc, should be explained, including code samples; right now it mentions a bunch of
  > things but doesn't show how an external crate would use them and for what. Each crate's readme
  > should give a very very very good level of understanding for an external crate to be able to
  > understand what to do with that crate.
  >
  > correct fava-events and write/review the remaining crates' readmes

  Current conversation; exact message time and session are not established. This authorizes
  writing the remaining crates' READMEs once `fava-events` is corrected under it; no separate
  permission gate follows the pilot.

- The user rejected the first internals architecture guide (landed in commit `2101225`) for form,
  the same complaint as the first `fava-events` README, and objected to an agent routing a direct
  question through a subagent instead of answering it:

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
  > with its own code path." ---- isn't that just a fucking overfitted thing you are saying
  > because, at one point, I said that if there were some fucking watch() function it shouldn't
  > have its own code path... which is fucking obvious.... it pisses me off so much when you
  > fucking act so retarded and add bullshit that I said it was wrong and you simply fucking add
  > noise instead of removing wht was wrong!!!!
  >
  > and now you are just fucking parroting back to me what I say....
  >
  > are you going to do something or are you just amusing me?

  Current conversation; exact message time and session are not established. Two separate
  failures: the outline did not match what was asked (which sections, what each covers, what
  would illustrate it) — what was delivered instead read like a nearly-complete guide draft. The
  guide itself also failed on its own terms: it kept a rejected design ("a separate watch call
  with its own code path") as a stated non-feature instead of simply not having it, and its prose
  was narrated and noisy rather than a normal technical document — the same style failure as the
  first `fava-events` README's rejection.

- After reading the first paragraph of the `fava-events` README, the user objected to it
  mentioning responsibilities the crate does not own and the crates feeding it, and expected the
  same faults elsewhere:

  > I've only read the first paragraph of the first readme and I already seek responsibilities that
  > are not owned by fava-events being mentioned in fava-events.
  >
  > "takes a record out of every view." => fava-events doesn't have views! or at least it
  > shouldn't! it just says "this event is expired" or shit like that; the views are something that
  > someone else compputes!
  >
  > "Relay and Publications feed it full records through the same injected callback" =>
  > fava-events shouldn't care if its fava-events or publications or whatever the fuck, *something*
  > sends it something via the callback; that's it. You even said "neither is a privileged source,
  >   and neither becomes an  fava-events  dependency." except that you are even mentioning it on
  > the fucking eadme?!??!?!?!??!
  >
  > I have literally not read beyond this single paragraph, but I would be shocked if this is not
  > something that has been repeated all over the place....

  2026-10-18 15:13 UTC, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2`, message `94a170c4`.

- Continuing the same review, the user separately rejected describing a crate's settled design as
  an absence — what a feature is not, or cannot be changed to — rather than stating the contract
  positively:

  > "There is no
  >   optional or toggleable cache and no way to change it later:"
  >
  > FUCKING STOP SAYING WHAT THERE IS NOT AND WHAT IS FUCKING NOT! Why on fucking earth would you
  > write that it's not optional and that there's no way to change it later???!?!?! ffs sake!!!!
  > FUCK!!

  2026-10-18 15:14 UTC, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2`. Rejects stating a
  settled design as what it lacks or cannot later become, throughout a README, not only its
  introduction; the agent's reading of the positive form this takes is recorded in A11 (misc.md).

- After the assistant said it was “removing that negative”, the user clarified that the
  correction must cover the same pattern in other places:

  > "I'm removing that negative"... I seriously hope you fucking retard don't just remove THAT one
  > negative instead of ensuring that you don't leave that kind of fucking bullshit behind in
  > other places

  2026-10-18 15:16 UTC, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2`. The fix is a sweep of
  every section for the same pattern, not a point patch on the sentence quoted.

- The user objected to the cost of reading the event cache for each arriving event (2026-11-01,
  Claude Code session `467915fe-4232-47ca-a9ab-07130e65d4b1`):

  > this machinery checking the event cache one by one for each one of them seems pretty crazy

  and, of what relays send:

  > relays sending in hundreds of events within less than a second

  Recorded as A50 in [event-store](specs/event-store.md).

- The user ruled on the directory layout of event cache adapters (2026-11-06, Claude Code session
  `9417d933-227f-4a70-a9e7-fac540112da7`), after
  `crates/encryption-store/fs` was laid out as one directory per backend family:

  > event cache adapters should follow the same layout

  Applied as `crates/event-store/memory` and `crates/event-store/sqlite`, with the trait crate
  staying top-level at `crates/fava-event-store`. Recorded in [fava](specs/fava.md) A13.

- The user objected to the name of the pool accessor and proposed another (2026-11-06, Codex
  session `01a1b08d-7d4d-7c00-a4e8-7e788bbf22b2`; exact UTC message time unavailable):

  > I dont like the fava.relays().relays() thing
  >
  > wouldn it make more sent to be fava.pools().relay("wss://....") ?

  The agents recommended the singular `pool()`, since `Fava` holds one shared pool, giving
  `fava.pool().relay(url)` and `fava.pool().relays()`. The user approved:

  > do it

  Recorded in [fava](specs/fava.md) A52.

- The user ruled on the directory of the publication store adapter (2026-11-06, Claude Code
  session `9417d933-227f-4a70-a9e7-fac540112da7`), asked whether `fava-publications-store-json`
  should move to `crates/publications-store/json` to match the adapter layout:

  > yes, fucking move it

  Applied as `crates/publications-store/json`, package name unchanged. Recorded in
  [fava](specs/fava.md) A13.

- The user asked for a subscription over the hashtags the user's follows have subscribed to
  (2026-11-06, Claude Code session `9417d933-227f-4a70-a9e7-fac540112da7`):

  > what would it look like to make a subscription that shows a feed of hashtags the people that the user follows have subscribed to? everything should be reactive such that a change in my follow list and/or the lists of my follows would make the thing change

  and then, on where to read the lists from and for a showcase:

  > no, it's ok to read the 1xxxx for now from the normal relays; I want to see a fava repl showcase showing this; can we have that? use fa984bd7dbb282f07e16e7ae87b26a2a7b9b90b7246a44771f0cf5ae58018f52 as the pubkey to show follows from

  Built as `examples/fava-repl/showcase/feed-hashtags` and `feed-hashtags-reactive`. Recorded in
  [e2e-apps](specs/e2e-apps.md) A115.

  Then (2026-11-06, Claude Code session `9417d933-227f-4a70-a9e7-fac540112da7`):

  > make pubkey use input!(...) with option pablof7z (fa984bd7dbb282f07e16e7ae87b26a2a7b9b90b7246a44771f0cf5ae58018f52) and fiatjaf (find his pubkey at _@fiatjaf.com)

  `_@fiatjaf.com` resolved to `3bf0c63fcb93463407af97a5e5ee64fa883d107ef9e558472c4eb9aaaefa459d`.
  The script asks unless `--var pubkey` is given.

  Then, on the script's `wait!` statements (2026-11-06, Claude Code session
  `9417d933-227f-4a70-a9e7-fac540112da7`):

  > why is there a wait at all?! this is supposed to be reactive! why is ANY waiting required? things should render as they happen, not by some wait statement! if soemthing needs to wait then that means we need to fix things either on fava or on fava-repl

  > ValueSubscription would be a good fallback, but, like I said, for, for example, the hashtags shit we should have a fava-repl renderer like relay traffic shit has … `$tags_widget = TagMapWidget($tags)` … also, why does $fava.follows(...) and the $tags subscription need the .start()? if it's nested under the $feed subscription; shouldn't they get auto-started?

  and on building it:

  > yes, and check if the REQ effectively runs only once or if it (incorrectly) duplicates

  Recorded in [e2e-apps](specs/e2e-apps.md) A115.

- The user complained about the command to run a showcase,
  `tools/bazelw run //examples/fava-repl:fava-repl -- -c /dev/null --var pubkey=… "$PWD/examples/fava-repl/showcase/feed-hashtags/feed-hashtags.fava"`
  (2026-11-06, Claude Code session `9417d933-227f-4a70-a9e7-fac540112da7`):

  > why such a crazy command line to simply run fava-repl? "tools/bazelw run //examples/fava-repl:fava-repl" ?? -c /dev/null? why do I need that?

  Applied as `tools/fava-repl` with relative paths. Recorded in [e2e-apps](specs/e2e-apps.md) A116.

- The user asked to delete `e2e-terminal` and every test that uses it, and to make the in-memory
  publication store an adapter of its own (2026-11-06, Claude Code session
  `9417d933-227f-4a70-a9e7-fac540112da7`):

  > I want to get rid of e2e-terminal and any test that uses it -- if anything wants to check tht something works as expected from a human perspective it could just use zellij instead of remaking a terminal multiplexer from scratch... that makes no sense! but regardless, using a terminal emulator to test a widget sounds kinda like something stupid is being done somewhere....
  >
  > MemoryPublicationStore could just fuckign simply be an adapter in fava itself, instead of a fava-repl thing, like we havre for the event cache in-memory, this should be a publications-store/in-memory

  Recorded in [e2e-apps](specs/e2e-apps.md) A117 and [publications](specs/publications.md) A44.

- The user asked to compose showcase setup with `run!` instead of repeating it (2026-11-06,
  Claude Code session `9417d933-227f-4a70-a9e7-fac540112da7`), after asking why each showcase
  builds its own `$fava` and runs with `-c /dev/null`:

  > can't we do a composition using the `run!()` thing so that each showcase can know what it's going to get insetad of repeating the same thing over and over?

  Recorded in [e2e-apps](specs/e2e-apps.md) A120.

- The user asked why the setups are showcases and not commands, and for people as commands
  (2026-11-06; session id and exact UTC message times unavailable), about `showcase/plain`,
  `showcase/plain-sqlite`, `showcase/debounced`, `showcase/routed`, `showcase/real-relays` and a
  proposed `run!("showcase/people")`:

  > but why are those "showcases" and not "commands"?
  >
  > I think it would ber better to have run!("commands/alice") and then the same for bob, carol, etc

  Recorded in [e2e-apps](specs/e2e-apps.md) A120.

- The user asked for an `input!` macro that asks for a variable a script needs (2026-11-06; session
  id unavailable), then corrected its operator:

  > add to the repl an `input!("<question>", <optional-options...>)` macro so that things that depend on a variable like examples/fava-repl/showcase/relays-traffic-folding/relays-traffic-folding.fava that needs $relay can do
  >
  > $relay = $relay || input!("Relay to be used", [ ["Damus relay", "wss://relay.damus.io"], ["Primal relay", "wss://relay.primal.net"] ])
  >
  > which would show, if $relay variable is not set or provided, the "Relay to be used" as well as the labels of the options for me to choose from and also allowing me to type something else instead

  The correction changes the `||` of the example (2026-11-06):

  > I think the operator is actually `??`

  `$relay ?? input!(..)` holds: the question and the option labels are shown when `$relay` is not
  set, and the person can pick one or type something else. Recorded in
  [e2e-apps](specs/e2e-apps.md) A119.

- The user asked for an offline simulator in the REPL (2026-11-06; session id unavailable):

  > I want to be able to have an "offline" simulator on the repl. the idea would be to be able to easily play with the offline-first featues of fava.

  Recorded in [e2e-apps](specs/e2e-apps.md) A122.

- The user asked to show relay-specific optimistic publication in the existing offline-first
  showcase (2026-11-09, Codex session `01a1bfc8-1d8c-7c52-add0-189d074b9429`; exact UTC message time
  unavailable):

  > we should extend the offline-first showcase to make this support visible

  "This support" refers to the approved in-memory intended-relay associations in the shared event
  cache, which make relay-restricted reads show events while publication to those relays is pending.
  Recorded in [e2e-apps](specs/e2e-apps.md) A122.

- The user learned that about 37 hand-written fake `Transport` implementations exist across tests and
  READMEs and asked for them to go (2026-11-07; session
  `9417d933-227f-4a70-a9e7-fac540112da7`):

  > holly shit, that's insane.... we should fucking get rid of all that shit; does fava-transport-mock provide everything needed?

  He then limited what grows `fava-transport-mock` (2026-11-07; same session):

  > let's not just add blindly all the mock is missing just because a fake is using it; let's consider whether the thing that might be missing is justified to exist before blindly adding things

  He then approved the proposed additions to `fava-transport-mock` (2026-11-07; same session):

  > yes, go ahead

  Recorded in [verification](specs/verification.md) A30.
