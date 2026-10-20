# Resolution review: events

Master checked: `40187b4` (`git -C /Users/pablofernandez/Work/fava2 log -1 master`). All code
facts below come from `git show master:<path>` or `git grep … master` run in this review. Line
numbers are master's.

### fava-events A3: a copy of a held event is verified again (not met)

Today: `Events::accept` asks `store.has_event_id`; on `Ok(true)` it runs the full `verify(event)`
(id, then Schnorr) before saving the copy's relay as a source
(`crates/fava-events/src/lib.rs:553-567`, `verify` at `:952-960`). The test
`forged_held_copy_is_verified_and_adds_no_source` (`:1394`) pins this. After the save the record is
read back by id to deliver the added source (`:682-687`).

His words:

> Even verify the ID is retardedly wrong; only verify the event and signature if it’s going to be ingested because it’s a new fucking event!!!

2026-09-14 13:16, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`.

> when relayB sends us event 1 after we have already verified event 1's signature (because relayA already sent it or because it was already in our database somehow) we skip signature verification but we byte-for-byte check that the signature is what we expect.

2026-08-12 18:11, Codex session `019ff728-c799-71e3-89b8-ef6f008c98a5`.

> 1. then just compare the signatures, if equal then that relay sent a good event, if not equal skip it

2026-08-17 15:47, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`.

> whatever the fuck 1782 or anything else says: sig verification MUST ONLY HAPPNE ONCE! ONLY AT EVENT INGEST -- THAT'S IT

2026-08-17 15:15, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`.

Searched for any later word backing full re-verification (`compare the sig|string comparison|byte-for-byte|only verify|verify the ID|false (relay )?source|re-?verif` over both person files): none. The
2026-09-15 choice (forged copy must not add a false source) was an agent's; he was not asked.

Verdict: SETTLED.

Work: code. `fava-events` (`lib.rs:553-567`, `:682-687`), `fava-event-model` (`VerifiedEvent`
has only the checking constructor, so a copy cannot reach `save` without Schnorr). Read the held
record by id before the save (the read already happens after it, so no extra query), compare the
copy's `sig` bytes with the stored one; equal: save the source and deliver; unequal: refuse that
event alone ("skip it"). The copy's id is not recomputed. Needs a way to hand the store a record it
already holds (the stored event is already verified), which is the only design point. Replace the
test above with one that proves no Schnorr on a matching copy and refusal on a different signature.
Size S-M. Risk low: a relay can still claim a source by replaying the exact signed bytes, which is
what "sent a good event" means. Depends on nothing; touches the same lines as the cache-off item,
so land it first. Plain change, no OpenSpec.

### fava-events A13: `Events::query` and `Events::count` still present (not met)

Today: `pub fn query` (`crates/fava-events/src/lib.rs:771-785`) and `pub fn count` (`:787-801`)
forward to the store. Callers across `crates` and `examples`
(`events\(\)\.(query|count)|Events::(query|count)|events\.(query|count)\(`): only
`fava-events/src/lib.rs:1346` (unit test) and `fava-events/tests/batch.rs:53`. `Fava::query` and
`Fava::count` do not use them: they go through `Subscriptions::query/count`
(`crates/fava/src/lib.rs:261-266`, `:340-347`; `crates/fava-subscriptions/src/lib.rs:1118-1146`).
The pad's claim that `Fava::count` sits on `Events::count` (`notes-dx.md` line 42) and that `count` "is
not reachable via fava" (`default.md` item 16) are both stale.

His words:

> what's "Events::{query,count}" for?

2026-09-14 16:23, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`.

> remove

2026-09-14 16:24, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. Answering an agent
that recommended removing both, leaving `new`, `accept`, `watch`.

Verdict: SETTLED.

Work: delete. `crates/fava-events/src/lib.rs:771-801`, the unit test at `:1334-1352`
(`query_strips_filter_search_before_store`), `tests/batch.rs:53` (read through a watch opening
instead). Size S, risk none (no production caller). After it, `EventStore::count` has no caller
outside the stores and their conformance suite; that belongs to the fava-event-store reviewer (the store
spec records he asked to keep `count`). Plain change.

### fava-events A12: `WatchOptions.sources` unused

Today: `WatchOptions { include_history, sources }` (`crates/fava-events/src/lib.rs:65-81`), applied
in `offer_matched_added`/`matches_sources` (`:120-160`) and passed to `store.query` (`:717-722`,
`:745`). The only production builder, `Subscriptions::open`, passes `sources: None` twice
(`crates/fava-subscriptions/src/lib.rs:1206-1219`); fava-subscriptions applies the scope's exclusive
relays itself (`:823-828`, `:1885-1890`), fed by `fava` (`crates/fava/src/lib.rs:366`).

His words:

> fava.query/count having the "restricted to sources" -- isn't that what .scoped() is for? that sounds like a different way of expressing the same thing which is something we explicitly dont want

2026-09-15 07:36, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`.

> Request::from shouldn’t be kept because of a fucking test!

2026-09-11 15:42, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

Verdict: RULE-DECIDED (one door per thing: source restriction lives in the scope, applied once by
fava-subscriptions; no API kept for tests).

Work: delete `WatchOptions::sources`, `WatchShared::sources`, `matches_sources`; the watch query
passes `None`. If `include_history` is the only field left, replace `WatchOptions` with a plain
`include_history: bool` argument on the one `watch` (see Simplify). Tests in
`fava-events/tests/watch.rs` that use `sources` go. Size S. After it, `EventStore::query`'s
`sources` parameter has no production caller (hand to event-store). Plain change.

### fava-events A17: NIP-50 search still honoured by the store (not met)

Today: `fava-events` strips `search` in four places (`lib.rs:292`, `:712`, `:780`, `:796`);
fava-subscriptions strips it on every open (`crates/fava-subscriptions/src/lib.rs:1180`); `fava-relay`
strips it when encoding REQ/COUNT (`crates/fava-relay/src/wire.rs:84`). The store still matches it:
conformance cases `crates/fava-event-store/tests/conformance.rs:641`, `:650`, `:833` (case named
`filters_time_limits_distinct_ties_and_search`, `:763`, `:1178`) and the benchmark "search limit
20" (`crates/fava-event-store/tests/bench.rs:154-221`, `:317`). Positive control: the same grep
finds the strips above.

His words:

> completely remove from everything anything related to nip-50 search; it's too early to support that

2026-09-15 15:06, Pi session `01a0a459-62a9-73e9-b1f0-ef5d0d30cc12`.

Verdict: SETTLED.

Work: delete. Store side: the search conformance cases and the bench case (fava-event-store files).
fava-events side: the four strips go with `Events::query/count` (two of them) and with a single strip
point; fava-subscriptions is the only way filters reach `fava-events` and relays, so its strip
(`:1180`) is the one kept, and `wire.rs:84` stays only if `Relay::count`/`req` stay public to apps
(relays reviewer). Size S. Plain change.

### fava-events cache-off write: a cache-off scope still writes to the cache (not met)

Today: `Events::accept(events, source)` takes no scope; every verified non-ephemeral event of a
batch goes to one `store.save` (`crates/fava-events/src/lib.rs:648-649`). The scope's `cache`
reaches `fava-events` only as `include_history` on the caller watch
(`crates/fava-subscriptions/src/lib.rs:1206-1211`; `crates/fava/src/lib.rs:362`), which gates reads
(`crates/fava-events/src/lib.rs:742`, `:310`).

His words:

> 10 no. Also, ephemeral events should never be written to the cache. One ray REQ serves several subscriptions but it’s not the event cache the one that multiplexes to active observers like I said a million times! It’s fava-events the one that matches and delivers to active subscribers. Event cache is completely separate responsibility!!!

2026-09-11 15:42, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Item 10 was
"`cache: false` affects reads only, and every event is still written to the cache … One relay REQ
serves several scopes, so 'don't store' can't be per scope."

> 6 no

2026-09-11 18:11, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Item 6 was
"Replacements and deletions always reach the cache, even with cache off?".

Later words on the cache (`cache ?: ?false|cache off|written to (the )?cache|don.t (store|cache)`
and the 2026-09-17 "sources.cache = query the cache?") speak of reading only; none withdraws it.

Verdict: SETTLED (outcome). The mechanism is the agent's: his reason in the same message is that
`fava-events` does the matching, so `fava-events` is where the per-event decision can be made.

Work: code, M. `fava-events` already finds the matching watches for each event (matcher). Save an
event unless every watch it matches opened with the cache off; an event no watch matches is saved
(no scope said otherwise). Match before `save`, deliver after it, so save-before-deliver holds.
Replacements and deletions follow the same rule ("6 no"). Files: `crates/fava-events/src/lib.rs`
(`accept`, `WatchShared` keeps its `include_history`); no signature change to `accept`, no change in
`fava-relay`. Risk: an unsaved event that a cache-off watch holds is not in the store for the
held-copy and newest-version checks, so a second copy is treated as new and verified again; that is
correct for a never-ingested event. Needs the Opus design review before building; spec edits in
events, scope and event-store. Plain change is enough.

### fava-events A11: expiry while a watch holds the event (Open in the spec)

Today: `fava-events` has no expiry code (`git grep -i expir master -- crates/fava-events/src`:
empty). fava-subscriptions, the only reader of watches, keeps an expiration index and removes an expired
record from every open subscription at its deadline (`crates/fava-subscriptions/src/lib.rs:607-608`,
`:692-694`, `:810-848`; positive control for the grep). The store excludes expired events on reads.

His words:

> Expire shouldn’t be something an outside caller calls; the store should apply expiring events

2026-09-11 13:38, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

> I don't understand your retarrded monday vs tuesday question, but it smells like this is more of your retarded overcomplciation shit

2026-09-14 14:07, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. Answering whether
watches apply replacement, deletion and expiry themselves; the 11:05 option with a `fava-events`
expiry timer was the one he did not pick.

Verdict: RULE-DECIDED (one door per thing: what the app observes already loses the expired event,
at its deadline, in fava-subscriptions; a second expiry path in `fava-events` would repeat it).

Work: spec only, S: close A11 in `docs/specs/events.md` ("an open watch is not told; fava-subscriptions
removes it"). No code.

### fava-events A19: the unsent publication's Event does not go through `fava-events` (Open)

Today: `Publications` calls `events.accept([event], Source::Local)` only for a signed event it is
accepting (`crates/fava-publications/src/lib.rs:2085-2091`). Before that, fava-subscriptions merges the
publication level into every result itself: a `PublicationEvents` source
(`crates/fava-subscriptions/src/lib.rs:416-441`), a second "support" watch per subscription whose
filters are each publication's id, coordinate and author deletions (`support_filters`, `:495-506`;
opened at `:1213-1229`, refiltered at `:2123-2135`), and its own ranking of versions (`EventRank`,
`:518`) and source merge (`merge_sources`, `:508`). 119 non-test lines of `fava-subscriptions`
mention publications or support.

His words:

> someone, perhaps fava-events, just asks to fava-publications, in the same way it asks to whatever event cache exists "hey, I have this new observation thingy with this filter, what events do you have stored that match it?" it also asks fava-publications "hey, do you have a filter that matches this thing?" and when a new fava-publication happens fava-publications sends it to fava-events accept() thing, yes, even before its fucking signature arrives.

2026-09-15 11:27, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`.

> When a signature fucking arrives and the signed event is .accept(signedEvent) again, it would just be fucking delivered to the fucking observers that are interesetd in something that matches its fucking filter!!!

2026-09-15 11:43, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`.

> well simplify all this garbage, delete unneeded machinery -- don't leave shit behind openspec-propose

2026-09-19 07:27, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`. Agreeing to "one event level
that every admitted publication enters immediately"; the proposal did not say which crate holds it,
and the agent built it in fava-subscriptions.

> I might be persuaded that my thinking here is not correct, so feel free to push back, it's more of an instinct that I have

2026-07-26 23:35, Claude Code session `d736eb69-e133-4baa-a046-666d7e0bb2ec`.

Verdict: OPEN. His 09-15 words point at `fava-events`; his 09-19 agreement is silent on the crate;
following 09-15 changes what `fava-events` is (today: only verified events; then: also the app's
unsigned events, never verified, never stored) and makes it read from fava-publications, a new
dependency direction.

Question: Should your not-yet-signed note travel the same road as a relay's event, through
`fava-events`, as you said on Sep 15, instead of fava-subscriptions blending it in one level up as
master does now?

```rust
// Sep 15 shape
publications.publish(note)            // queued, unsigned
  -> events.accept([note], Source::Local)   // delivered at once, not verified, not stored
signer returns
  -> events.accept([signed], Source::Local) // same id, delivered again, verified, stored
new subscription opens
  -> fava-events backfills from the store AND from Publications
```

Master today: fava-subscriptions opens a second watch per subscription just to follow your queued
notes' ids, coordinates and deletions, and ranks versions itself.

Recommendation: yes, take the Sep 15 shape. Replacement, deletion and "better version" then happen
in one place for relay events and your own, and fava-subscriptions loses its publication merge (support
watch, `EventRank`, `merge_sources`). Cost L; it lands after the held-copy change (the signed
re-accept of the same id must not be refused as a signature mismatch against an unsigned copy,
which is why unsigned events are never stored).

### fava-events A20: a relay that sends a forged event is not flagged (Open)

Today: `fava-relay` drops every accept result (`let _ = owner.accept(events, source);`,
`crates/fava-relay/src/relay.rs:792`). `evil|misbehav|forged` over `fava-relay`, `fava-relay-pools`,
`fava`, `fava-events` sources hits only test names (`fava-events/src/lib.rs:1357`, `:1394`;
`fava/src/lib.rs:1268`); control: `BadSignature` hits `fava-events/src/lib.rs` 5 times.

His words:

> if the relay provides us with an invalid signature that relay is evil and we'll flag this to the app in some way, perhaps disconnect from the relay or something

2026-07-11 08:00, Claude Code session `fc712473-8d8b-4d5f-86cd-61b78dbc8b41`.

> when relayA or relayB sends us a bad signature (because it fails schnorr validation or because its byte-for-byte != of what we expected) we flag that relay as evil in some way and we, in some way, let the app know, or ban the relay or something like that (I don't know if this is designed anywhere in NMP yet, if it's not, let's just add it as a gh issue withe BDD scenario to tackle later)

2026-08-12 18:11, Codex session `019ff728-c799-71e3-89b8-ef6f008c98a5`.

Verdict: OPEN. Three times he wanted the app told; each time "in some way", and on 08-12 "to
tackle later". What the app sees is a product call.

Question: When a relay sends a forged event, should the app just be able to see it on that relay
(for example `relay.forged_events()` counting them), or should fava2 also stop using that relay?

Recommendation: only the fact, on the relay's state: fava-relay stops discarding the accept
results and counts `BadId`/`BadSignature` per relay. It reports what is and leaves banning to the
app. Size S-M, in the relays area; after the held-copy change so a signature mismatch counts too.

### fava-events A21 and pad: `Fava::accept`

Today: `pub fn accept(&self, event: Event)` accepts one event as `Source::Local`
(`crates/fava/src/lib.rs:247-254`). Callers outside `fava`'s own tests: none in `examples` or
production crates (`\.accept\(` over `examples`, router and protocol crates hits only their tests,
`fava/tests/*`, and Python fixtures). The archived `save-before-delivery` change removed it ("an
app with a local event publishes it", `openspec/changes/archive/2026-09-15-save-before-delivery/proposal.md:34`);
`event-ingest-matching` added it back (commit `c62df02`, "app acceptance records Source::Local").
Searched his words for `accept\(|Fava::accept|fava\.accept`: none about the facade door (the
2026-09-15 12:01 `prime-context` argument text is an agent's pipeline description). `fava.publish`
already takes a signed `Event` (`EventInput::Event`, `crates/fava-publications/src/lib.rs:79-82`).

His words:

> fava.publish(event_builder) -> goes into the publishing queue -- the event might be signed, might not be signed, regardless, it's literally the exact same code and the same structure and everything is the same

2026-09-19 07:25, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`.

Verdict: OPEN. Whether "show an event I got from outside the relays without sending it anywhere"
is an app job is a product call; the rules pull both ways (an unused public API gets an app; one
door per thing; no API kept for tests, and tests are its only users).

Question: Does an app ever need to show a signed event it got some other way (pasted, from a file,
from a QR code) without publishing it? If yes, `fava.accept(event)` stays and an e2e app command
uses it; if no, it goes and apps use `fava.publish(event)`.

Recommendation: delete it. Nobody asked for importing, its label `Source::Local` makes a stranger's
event look like your own publication, and every current caller is a test seeding the cache (they
can call `Events::accept` on the `Events` they built). Size S.

### fava-events pad: `Watch::current` and `Watch::refilter`

Today: `Watch::current` (`crates/fava-events/src/lib.rs:259-266`). Every caller is a test:
`fava-events/src/lib.rs:1305`, `fava-events/tests/watch.rs` (5), `fava-relay/src/tests.rs:582`,
`fava-subscriptions/src/lib.rs:4844-4946` (inside `mod tests` from `:2923`),
`fava/src/lib.rs:1288` (inside `mod tests` from `:377`).
Production reads `drain().current` (`crates/fava-subscriptions/src/lib.rs:1866-1970`).
`Watch::refilter` has three production callers (`crates/fava-subscriptions/src/lib.rs:1228`,
`:1851`, `:2134`): request inputs that change (for example authors from a live follow list).

His words:

> Request::from shouldn’t be kept because of a fucking test!

2026-09-11 15:42, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

Verdict: `current`: RULE-DECIDED (no API kept for tests; `drain()` already returns the current
records). `refilter`: NOT-A-THING (it does a production job; searched its callers above).

Work: delete `Watch::current`; tests read `drain().current`. Size S. `refilter` stays; see Simplify
for its `String` error.

### fava-events A24: a repost target is verified again after it leaves the store

Today: `RepostTarget::try_from` runs `VerifiedEvent::new` on the target
(`crates/fava-publications/src/lib.rs:212-221`); an `EventTarget` is built only `from_record`
(`:133`), that is from a record of the one event level.

His words:

> * events going out from the database MUST NOT BE FUCKING VALIDATED

2026-08-17 15:30, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`.

Verdict: SETTLED. The case the check still catches is reposting your own unsigned publication
(placeholder signature, test `ordinary_targets_accept_local_placeholders_but_repost_targets_verify`,
`:2901`); a "has a signature" check covers it without Schnorr.

Work: code, S, fava-publications area: replace the verification with a check that the target is signed.
Hand to the fava-publications reviewer.

### fava-events A5, A8: 4,096-entry memories

Today: `VERSIONS_CAPACITY`, `RECENT_CAPACITY` (`crates/fava-events/src/lib.rs:20-21`) bound the
newest-version LRU and the recent-ephemeral LRU.

His words:

> simply whenever there's a replaceable event coming in we check in an LRU "what's the currently known best version of coordinate X" if what comes in is worse we ignore, if its better we update the LRU and proceed

2026-09-14 15:55, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`.

Verdict: NOT-A-THING. The LRU is his design and a size is part of an LRU; his 2026-08-26 complaint
was about invented validation limits (tag counts, byte sizes), not memory bounds. The hand-written
LRU is slow, see Simplify.

Work: none here.

### fava-events A16: `e` and `p` (and `a`, `q`) are special in the matcher

Today: filters anchor first on ids, then on the smallest of the `e`, `p`, `a`, `q` sets, then
authors, then any other tag (`crates/fava-events/src/matcher.rs:319-365`). `e`/`p` values are
decoded from hex to 32 bytes on registration and on every incoming event tag
(`:97-105`, `:366-387`). A filter value that is not 64-char hex is dropped by `filter_map`
(`:369-371`); if all its values fail, the entry is filed under no anchor (`register_filter`,
`:184-203`) and never becomes a candidate, so `{"#p": ["not-a-key"]}` never receives the event that
carries that tag although `Filter::match_event` would match it.

His words:

> why would e and p be special in any way? I could have a filter for "#I" or "#n" or whatever.

2026-09-15 09:10, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`.

> there is no special path for watch/query/count.... everything is the same! exceptions are ALWAYS a tell that you are overcomplicating things

2026-09-19 07:26, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`.

> validating if an event has a malformed tag is not; almost all code should allow for completely broken events and still work with them

2026-09-03 08:14, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`.

Verdict: RULE-DECIDED (no special cases; broken input must still work).

Work: simplify + bug fix, S. Drop `Anchor::HexTag`, `hex_tags`, `decode_hex_tag` and the preferred
list; key every tag value as text and anchor on the smallest tag set, then authors, then kinds.
This also removes the per-tag hex decode on kind-3 lists with thousands of `p` tags, which his
2026-09-15 09:14 question named. Re-run the multiplexing measure (`crates/fava/tests/multiplexing.rs`)
before and after. Plain change.

### fava-events A25, A23: no finding

`refilter` (A25) is covered above. A23 (`Clock` in `fava-event-model`): stores share it; nothing
contradicts a rule. No work.

## Simplify / cohesion

- `Events::query`, `Events::count` (`lib.rs:771-801`): second door to the store, tests only. Rule:
  one door; no API for tests; his "remove". (Item A13.)
- `WatchOptions.sources` and `matches_sources` (`lib.rs:65-81`, `:153-160`): second way to restrict
  sources; the scope does it in fava-subscriptions. (Item A12.) With it gone, fold `watch` and
  `watch_with_options` (`:697-769`) into one `watch(filters, include_history)`: production calls
  only `watch_with_options` (`fava-subscriptions/src/lib.rs:1206`, `:1213`); every `watch(...)`
  caller is a test, README or example (grep `(events|store|owner)\.watch\(`). Rule: one door.
- `Watch::current` (`lib.rs:259-266`): tests only; `drain()` returns the same map. Rule: no API for
  tests.
- Four `search` strips in `fava-events` (`:292`, `:712`, `:780`, `:796`) repeat fava-subscriptions'
  strip (`fava-subscriptions/src/lib.rs:1180`). Rule: one door; his NIP-50 removal.
- Hand-written `LruMap` (`lib.rs:425-460`): `touch` runs `order.retain` over up to 4,096 keys on
  every `get` and `insert`, so each replaceable or ephemeral event on the ingest path costs O(n).
  Use an O(1) LRU (the `lru` crate; he asked about an LRU crate for the outbox map). Rule: the
  multiplexing path is the performance measure.
- Matcher `e`/`p` hex special case and the silent drop of non-hex values (`matcher.rs:97-105`,
  `:319-387`). Rule: no exceptions; broken input works. (Item A16.)
- `Watch::refilter` returns `Result<(), String>` (`lib.rs:288`), and the watch keeps an
  `Arc<dyn Fn>` closure over the store only to run that query (`:100`, `:716-722`); fava-subscriptions
  turns the `String` back into `EventStoreError` (`fava-subscriptions/src/lib.rs:1228-1229`).
  Return `EventStoreError` and hold `Arc<dyn EventStore>`. Rule: say what is; no invented wrappers.
- `RetentionCountMismatch` (`lib.rs:650-663`, `:966-982`): a guard against a store that breaks its
  own contract. Rule: no safety machinery unasked. Goes with the fava-event-store decision on what `save`
  returns (hedged there), so hand to event-store.
- Adjacent, not events' to change: `examples/e2e/publish-as-account/main.rs:118-121` reads
  `Events::watch` directly to count stored events, although apps read only through `fava`
  ("THERE ARE NO DIRECT CONSUMERS", 2026-09-14 18:35). Hand to e2e-apps.
- Adjacent: after A12 and A13, `EventStore::query`'s `sources` argument and `EventStore::count`
  have no production caller (`fava-events` passes `None` at `lib.rs:683`, `:836`, `:871`, `:887`).
  Hand to event-store.

## Summary

Counts: SETTLED 5 (A3 held copy, A13 query/count, A17 NIP-50, cache-off write, A24 repost check);
RULE-DECIDED 4 (A12 sources, A11 expiry, `Watch::current`, A16 matcher); OPEN 3 (A19 unsigned
through `fava-events`, A20 forged-event relay, `Fava::accept`); NOT-A-THING 3 (`Watch::refilter`,
A5/A8 capacities, A23/A25 group).

Order (smallest and independent first):
1. Delete `Events::query/count` and `Watch::current`; drop `WatchOptions.sources` and fold the two
   `watch` doors (S, one plain change in `fava-events`).
2. NIP-50: remove the store's search cases and bench, and the `fava-events` strips (S; strips
   partly vanish with step 1).
3. O(1) LRU and matcher without `e`/`p` special cases, measured with the multiplexing test (S).
4. Held copy compared by signature, no Schnorr (S-M; changes how a held record reaches `save`).
5. Cache-off scope does not write (M; after 4, same code; Opus review first).
6. Repost target signed-check (S, publications) and the spec edit closing A11 (S, docs).
A19, if he says yes, comes after 4 and 5 (L).
