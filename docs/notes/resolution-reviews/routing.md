# Resolution review: routing

Master is `40187b4`. Every master claim below was checked this turn with `git -C /Users/pablofernandez/Work/fava2 show master:<path>` or `git grep … master`. Corpus searches ran over `fava2-person.jsonl` and `predecessors-person.jsonl` (`python3 s.py '<regex>'`, case-insensitive, whole text).

### fava-routing R1 Indexers receive kind 0, kind 3 and kind 1xxxx publications

Today: `Outbox` uses its indexers only for the kind-10002 lookup (`crates/fava-router-outbox/src/lib.rs:146-153`, the `on_indexers.subscribe` call). Its publication branch (`:387-407`) adds only the author's write relays and the recipients' read relays, so an indexer never receives a publication. `PublicationRouteRequest::kind()` exists (`crates/fava-routing/src/lib.rs:106-108`), but no router calls it: `git grep -n -E '\.(kind|content)\(\)' master -- 'crates/fava-router-*' crates/fava-routing` returned exit 1. The same pattern does hit `crates/fava-publications/src/lib.rs:1715`.

His words:

> indexers: always publish kind:0, kind:3, kind:1xxxx events in them

2026-08-17 21:28, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. In NMP. I searched `indexer` across the whole corpus (14 messages) and found no later word that reverses or narrows it.

> outbox router needs indexer relays too on the ::new()

2026-09-03 08:50, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`.

Verdict: SETTLED.

Work: code + spec. `Outbox` already holds the indexers. For a publication whose `kind()` is 0, 3 or 10000–19999, `Outbox::routes` also returns each indexer, with empty `covers` so `Fallback` is unaffected. Add one outbox test: kind 0 reaches the indexer and kind 1 does not. In `docs/specs/routing.md`, remove "Indexers … never receive a publication" from Design and the item from "Requested, not met". Size S, low risk, nothing depends on it. A plain change is enough.

### fava-routing R2 The outbox map is an LRU of 1000 entries, built on an LRU crate

Today: `const CAPACITY: usize = 10_000;` (`crates/fava-router-outbox/src/lib.rs:21`). The LRU is written by hand: `entries`, `by_use` and `tick` (`:520-529`), `evict_over_capacity` (`:614-623`) and the touch in `routes` (`:627-640`). A second hand-written LRU exists in `crates/fava-events/src/lib.rs:425` (`struct LruMap`). Master has no LRU crate: `git grep -n -i -E '^(lru|quick_cache|moka|schnellru)' master -- Cargo.toml` returned exit 1. `hashlink` is already in `Cargo.lock:1220` as a transitive dependency, and it ships an `LruCache`.

His words:

> LRU 1000 entries

2026-09-10 11:45, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. He was answering an agent's question on the map's size.

> 2. for the memory budget, yes, that sounds good -- we should probably use an actual lru crate instead of implementing our own?

2026-09-07 09:26, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

> to be clear, outbox lookup memory should be an LRU map of pubkey<>relays

2026-09-13 21:13, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

Verdict: SETTLED for the size (1000). RULE-DECIDED for the crate. His words lean that way as a question, and choosing a dependency is an implementation call he leaves to agents ("Decide implementation … yourself", AGENTS.md "Working with the user"). One LRU implementation instead of two also follows "One way to do a thing" (`docs/specs/product.md`, Rules every area follows).

Work: code + spec. Set `CAPACITY` to 1000. Replace `entries`/`by_use`/`tick` with a crate LRU; `hashlink::LruCache` adds no new package to the lock file. Keep `by_event` beside it. Once the crate is in, replacing `fava-events`' `LruMap` with it belongs to the fava-events area; hand that off rather than absorbing it here. Size S, low risk. It touches the unit tests at `:733-751`, which use `CAPACITY`. A plain change is enough.

### fava-routing R3 A publication is not sent to all of a recipient's relays: same criteria for reads and writes, at most two per pubkey

Today: for reads, `pick_relays` (`crates/fava-router-outbox/src/lib.rs:443-474`) greedily picks relays until each author is on `RELAYS_PER_AUTHOR = 2` (`:23`). For publications, `routes` adds every write relay of the author and every read relay of each `p`-tagged recipient, with no cap (`:387-407`).

His words:

> note: there's a "for reads the engine takes at most ..." -- no difference between read/write -- both need to exercise the same router-specific criteria on what routes are returned.

2026-09-10 11:01, Pi session `01a08ae6-9a2e-7672-bf25-4124eca0da8c`.

> 1. what happens if one of the tagged pubkeysh as 1000 relays in their inbox relay list? will we try to write to all of them? we shouldn't -> we should select max 2, prioritizing the relays that we are already connected or that we will have to connect to; … I don't know, this is pretty complex, so I leave it to you; this is not critical either, but we certainly shouldn't just publish to ALL the relays a 10002 event instructs us to because then we would make NMP apps very easily DoSed.

2026-08-11 18:07, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`. In NMP.

> route only grows, yes, that's fine.
>
> ranking relays, something for the future, to keep track of, not to do now at all

2026-09-10 11:26, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

Verdict: SETTLED for recipients. Their read relays go through the same `pick_relays` as reads, capped at 2 per pubkey and shared across recipients. The "prioritize connected relays" half is ranking, which he parked on 2026-09-10. Swapping out an unreachable pick is also not wanted: he left it to the agent as "not critical", and a route only grows. The author's own write relays are OPEN (R3b).

Work: code + spec. In the publication branch, build `candidates` (recipient → read relays) and run `pick_relays` over them, keeping the picks in `OutboxWork::picked` as reads already do so that later passes add rather than reshuffle. Add tests: a recipient with 5 read relays gets 2, and two recipients sharing a relay get it once. In the spec, remove the item from "Requested, not met" and fix the Design sentence "without a cap". Size S, low risk. The existing publication tests give each recipient one read relay (`crates/fava-router-outbox/tests/outbox.rs:588,606`), and no `relay_list(` call in that file lists three or more relays, so they keep passing. Nothing depends on it. A plain change is enough.

### fava-routing R3b Whether the author's own write relays are capped too

Today: every write relay on the author's list gets the publication (`crates/fava-router-outbox/src/lib.rs:389-394`).

His words: the 2026-09-10 11:01 "no difference between read/write" above, taken literally, caps the author at 2 as well. The 2026-08-11 concern is a stranger's list ("one of the tagged pubkeys"). I searched `own write|my write relay|author's own|all my relays` and found nothing that decides the author's case.

Verdict: OPEN (a product call).

Question: When you publish, should your note go to all of your own write relays, or only to two of them like everyone else?

Example: Alice's list names 6 write relays. Today her note goes to all 6. Under a literal "same rule" it goes to 2 of them.

Recommendation: all of them. The author chose that list, so it carries no DoS risk, and followers reading any one of them find the note. Cap only other people's relays at 2. For reads, 2 per author is safe because the author's events should already be on all of their write relays.

### fava-routing R4 A routed publication is done when the routers have a finished result

Today: `RouterWork` has `routes` and `changes` and nothing else (`crates/fava-routing/src/lib.rs:155-164`). `RouteState` holds `id`, `revision` and `destinations` (`:209-225`). `Publication::is_terminal` returns false for any routed, unstopped publication (`crates/fava-publications/src/lib.rs:681-684`), and a test pins this (`:4896` `routed_work_is_never_terminal_…`). I searched for a finding or pending fact with `git grep -n -i -E 'finding_relays|pending|finished' master -- crates/fava-routing/src/lib.rs` and got exit 1. The same pattern does hit `crates/fava-routing/src/tests.rs` (`is_pending`, twice).

His words:

> 2. yes, we don't say "its done publishing" until we have a finished result from the routers, for example, in the case of outbox router it would be once we have an EOSE for the 10002 of the people we wanted to deliver to

2026-09-07 10:32, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

> and "do we have a 10002 for these three users" is very knowable: the moment we receive EOSE from the indexer relays we use we know, one way or another, whether we have a 10002 or not.

2026-07-28 21:03, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. In NMP.

> to be clear, publications doesn't name ANY router, it just says that it needs routes for the event, it doesn't know, but there could be 3 or 5 or 1 routers sending it results. publications knows NOTHING about whether there is 1 router or 5, whther there are fallbacks or not.

2026-09-10 09:20, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

> * no special forks should exist based on which router is active/inactive or providing results

2026-09-10 10:31, Claude Code session `13618b62-0315-46a3-8a57-7f49f568dedd`.

Verdict: SETTLED on what. The shape follows from his rules, and the agent decides it. The pad's "open direction" is a router-level fact, which fits those rules: publications learn "routers still looking" without learning which routers exist.

Work: code + spec.
1. Add one generic fact to `RouterWork`: whether the work is still looking. It defaults to "not looking". `Outbox` reports looking while any `Lookup` it retains for this route has not yet recorded an entry for all of its pubkeys (list or `NoList`). `RelayHints`, `AppRelays` and `Fallback` keep the default.
2. The engine folds that into `RouteState`, for example `finding_relays: bool` recomputed on every pass.
3. `Publication::is_terminal` for a routed publication becomes: not finding relays, and every destination answered.

The same fact serves the reads-side "finding relays" item (pad Pending 5), so one change closes both. An indexer that stays unreachable keeps the route looking, which matches his 2026-09-03 21:31 scenario ("when the indexer relay becomes reachavble later the subscription for the missing 2 pubkeys complete"). Size M, medium risk, since it touches `fava-routing`, `fava-router-outbox`, `fava-publications` and `fava-subscriptions` `Results`. It depends on nothing. R3 should land first, so that "done" is measured against capped destinations. Run an Opus design review before building. A plain change is enough.

### fava-routing R5 Reads that name pubkeys or events only in tags get routed (`#p`, `#e`, `#q`)

Today: `Outbox` builds its pubkey set from `filter.authors` alone (`crates/fava-router-outbox/src/lib.rs:416-422`), and `routes` reads only `filter.authors` (`:372`). `RelayHints` routes `ids` and `nevent` hints and never reads tag filters (`crates/fava-router-hints/src/lib.rs:56-70`). `git grep -n -E 'generic_tags|SingleLetterTag|Alphabet::' master -- 'crates/fava-router-*/src'` returned exit 1, and `generic_tags` does hit `crates/fava-events/src`. So `{kinds:[7], #p:[bob]}` reaches only app and fallback relays.

His words:

> * yes, the filter gap on outbox is real and should be addressed; send sonnet agents to review how welshman/ndk/applesauce do this; three sonnet subagents should produce an explanation with references to where this logic is, then another sonnet subagent should re-review to ensure they got the analysis right, then an opus subagent (single opus for all three repos) should receive the investigations with from those subagents including references and should double check that it works in that way and propose the right /cohesive /karpathy-guidelines /simplify design to do this properly.

2026-09-24 08:17, Claude Code session `7ec41cf4-7041-455e-a0e3-c30728765bf5`.

> routers should receive, as-is, whatever they need to route, the filter as is, the event as is, etc, etc.

2026-09-10 11:10, Pi session `01a08ae6-9a2e-7672-bf25-4124eca0da8c`.

Status of the procedure he ordered: it did not finish. Workflow `wf_7f2bde6b-ec4` ran the three per-library reports. In the digdig archive `~/.digdig/workspaces/fava/sessions/1917/chat.log` the reports carry `"second_review": null`, and the Opus designer's transcript ends with `[2026-09-24 08:23] <assistant> Login expired · Please run /login`. The promised output `/Users/pablofernandez/.claude/jobs/7ec41cf4/tmp/tagged-read-routing-design.md` does not exist (`ls` returned "No such file or directory"). I found no `#q` words from him: `s.py '#q|q tag|q-tag|quote tag'` returned nothing.

Verdict: SETTLED that the gap is fixed and how the design is reached. The design itself is the agent's.

Work: code + spec. Re-run the unfinished steps of his procedure: the three re-reviews, then the Opus design. Reuse the three reports stored in `1917/chat.log`. The candidate the Opus step should test, taken from `notes-client-capabilities.md` run 5: `Outbox` routes a read filter's `#p` values to those pubkeys' read relays through the same map and `pick_relays`, and `RelayHints` treats `#e`/`#q` values as it treats `ids` (the relays where those events were seen). Size M, medium risk. It depends on R3, since it shares `pick_relays`. A plain change is enough.

### fava-routing R6 NIP-19 hints beyond `nevent`: `naddr`, `nprofile`, and an `naddr` without hints

Today: the only door is `Request::event_references(impl IntoIterator<Item = Nip19Event>)` (`crates/fava-subscriptions/src/lib.rs:180`). It is passed to routers through `RoutedRead` (`crates/fava-routing/src/lib.rs:16-33`). `RelayHints` uses only each reference's `relays` (`crates/fava-router-hints/src/lib.rs:59-63`). `git grep -n -E 'Nip19Coordinate|Nip19Profile' master -- crates/fava-routing crates/fava-subscriptions crates/fava-router-hints` returned exit 1. `Nip19Coordinate` does hit `crates/fava-simple-groups/src/lib.rs:17`. An `naddr` read that the app writes as `{kinds, authors:[pk], #d}` already reaches the author's write relays through `Outbox`, which routes by `authors` (`crates/fava-router-outbox/src/lib.rs:372`).

His words:

> all we're doing is telling to NMP "I need to retrieve whatever is nevent1... or naddr1..., npub1, nprofile1... and let NMP deal with relay hints in the bech32, outbox, cache, replaceable versions coming out of order, deleted events, etc

2026-07-12 18:06, Codex session `019f5703-cb80-7b81-9d6e-95a7d708057a`. In NMP, phrased as a question ("…, right?").

> that naddr1 could have no relay hints in the bech32, but it could have an author who has a 10002 in some of the indexers and would allow us to find which relay that author uses and retrieve the article from there (obviously all this would just be standard NMP, not the gallery app).

2026-07-12 19:28, Codex session `019f5703-cb80-7b81-9d6e-95a7d708057a`.

Verdict: The hint-less `naddr` case is NOT-A-THING: an `naddr` filter names its author, and `Outbox` routes by author. The hints part is RULE-DECIDED. The words are hedged, but the direction (the library, not the app, handles bech32 hints) is plain, and "one way to do a thing" says to widen the existing door rather than add a second one.

Work: code + spec. `Request::event_references` accepts any NIP-19 reference that carries relays: `nevent`, `naddr` and `nprofile` (for example `nostr::nips::nip19::Nip19` or a small enum over the three). `RelayHints` unions their relays as it does today. Fold this into the `RoutedRead` deletion in Simplify S2. Size S, low risk. Nothing depends on it. A plain change is enough.

### fava-routing R7 A runtime-only "why this relay" view

Today: `Destination` is `{relay, filters, covers}` (`crates/fava-routing/src/lib.rs:132-140`), and `SelectedDestination` is `{relay, filters}` (`:196-199`). `git grep -n -i 'reason' master -- crates/fava-routing/src` returned exit 1, while `reason` does hit `crates/fava-publications-redb/src/lib.rs` (7 lines). A subscription has no door to its route: `git grep -n -E 'fn route\(' master -- crates/fava-subscriptions/src crates/fava/src` returned exit 1. The same pattern hits `crates/fava-publications/src/lib.rs:1218`.

His words:

> send a opus subagent to fix that hardcoded router types; the router should just declare the reason, which we should be able to compile in/out (i.e. we might enable for debugging, and remove otherwise).

2026-09-10 09:29, Claude Code session `13618b62-0315-46a3-8a57-7f49f568dedd`.

> 1. does this need a `Reason` type? can't it just be a string?

2026-09-10 09:40, Claude Code session `13618b62-0315-46a3-8a57-7f49f568dedd`.

> no need to persist that information beyond runtime. ------ this stuff is very cherry-on-top and shouldn't add much complexity or code at all

2026-09-10 10:31, Claude Code session `13618b62-0315-46a3-8a57-7f49f568dedd`.

Verdict: OPEN. The shape is settled: a string, runtime only, compiled in or out. Whether to build it now is his call, because he framed it as "ideally" and "cherry-on-top". Its real cost is a new door from a subscription to its route, which he has not seen.

Question: Do you want the "why this relay" text now, or later when an app needs it?

Example: `SelectedDestination { relay: "wss://a", filters, why: ["outbox: author alice", "fallback"] }`, behind a Cargo feature. fava-publications already expose their route. Reads would need a new `Subscription::route()`.

Recommendation: later. The routing explorer app already proves routing from the relays actually asked (notes-dx, "not needed here"), and no app is blocked without it.

### fava-routing R8 No loopback or LAN relay filtering now

Today: `git grep -n -i -E 'loopback|is_local|localhost|is_private' master -- 'crates/fava-rout*' crates/fava-relay-pools/src crates/fava-relay/src` returned exit 1. `RelayUrl` hits in the same paths (for example `crates/fava-relay-pools/src/lib.rs`, 14 lines). fava-routing admits local URLs (A25). The pad lists `no-local-relays-from-events` under "Superseded, not built".

His words:

> * I don't want to filter out 127.0.0.1 relays -- at least not now, maybe later we add some stuff on this space -- update pad

2026-09-24 08:17, Claude Code session `7ec41cf4-7041-455e-a0e3-c30728765bf5`.

Verdict: NOT-A-THING. Master already does what he asked, and the pad already records it.

Work: none. The spec's older 2026-07-12 and 2026-08-12 quotes are already marked "changed on 2026-09-24".

### fava-routing R9 Route preview ("what will this compute to")

Today: `Fava` exposes no routing door. `git grep -n -E 'pub fn (routing|route)' master -- crates/fava/src` returned exit 1, and the same pattern hits `crates/fava-publications/src/lib.rs:2344` (`Publication::route`). No NIP-17 crate exists.

His words:

> all we can do is provide via the nip17 crate a "what will this compute to" so that apps can easily show which relays would be used for a certain communication

2026-07-28 21:19, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. In NMP.

> * signer encryption, nip46 support are not to be done yet

2026-09-24 08:25, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`. Private messages are blocked by that parked work (pad "Blocked by parked").

Verdict: RULE-DECIDED. He asked for the preview of a NIP-17 crate, and that crate is blocked by parked signer work. "Build the smallest coherent product … Do not expand fava-scope speculatively" (AGENTS.md, Product authority).

Work: spec only. Change A23 from "Open" to "belongs to the NIP-17 crate when private messages are unparked". Size S.

### fava-routing R10 Routers are listed with a closure over `Fava` (A2)

Today: `pub fn routers(self, build: impl FnOnce(&Self) -> Routers) -> Self` (`crates/fava/src/lib.rs:183-190`). The spec calls this a departure from his `.routers([ router1, router2... ])`.

His words:

> I wanted that installing routers should be done at fava construction, no "install_routers" thing just like Fava::new().routers([ router1, outbox, whatever ])

2026-09-10 10:49, Pi session `01a08ae6-9a2e-7672-bf25-4124eca0da8c`.

> why can't the routers get fava? just change how its fucking built if its necessary....

2026-09-14 18:50, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`.

Verdict: SETTLED. The closure is the change "to how it's built" that he allowed so that routers get `fava`. It is still at construction, with no `install_routers`.

Work: spec only. In `docs/specs/routing.md` A2 and in `docs/specs/fava.md`'s not-met list, replace "departs from" with the 2026-09-14 reason. Size S. It overlaps pad question "fava A2", so tell the fava reviewer.

## Simplify / cohesion

- S1. `RelayHints::new(fava, relays)` has a second door for always-included relays. Its configured relays go into every route (`crates/fava-router-hints/src/lib.rs:26-29, 56`), which is exactly `AppRelays` (`crates/fava-router-app/src/lib.rs:8-30`). The only non-empty caller is the README (`crates/fava-router-hints/README.md:21`); every code caller passes `[]` (`crates/fava-router-hints/src/lib.rs:265,311`, `tests/routed_reads.rs:167`, `crates/fava/README.md:22`). This breaks his rule "app relay routers accepts relays that are always used" (2026-09-03 20:47) plus "there should (almost) never be two ways of doing the same thing" (2026-09-03 08:06). Fix: delete the parameter, making it `RelayHints::new(fava)`. S.
- S2. `RoutedRead` is a wrapper built only to be unpacked (`crates/fava-routing/src/lib.rs:16-33`; its one production caller is `crates/fava-subscriptions/src/lib.rs:2771`). Two types carry the same references (`ReadRouteRequest`, `:80-92`). Fix: `RouteRequest::read(filters, references)` and delete `RoutedRead`. Combine it with R6. S.
- S3. `Outbox::indexers()` (`crates/fava-router-outbox/src/lib.rs:95-97`) has no caller: `git grep -n -E 'indexers\(\)' master -- crates examples` hits only the definition. It returns what the app passed in and does no app job, so it is dead code ("Keep nothing just in case: remove dead code", AGENTS.md). Delete it. S.
- S4. `InstallError { AlreadyInstalled, Closed }` (`crates/fava-routing/src/lib.rs:483-487`) is matched only in `crates/fava-routing/src/tests.rs:284,287`. The one app door, `Fava::routers`, calls `.expect` on it (`crates/fava/src/lib.rs:186-188`). "No API kept for tests." Fix: `Routing::install` panics on misuse as `Fava::routers` already does, and the enum goes. S. Lower-crate tests that call `install` still work.
- S5. `RouteId` / `RouteState::id()` (`crates/fava-routing/src/lib.rs:179-185, 216`) is read only by one publications unit test (`crates/fava-publications/src/lib.rs:4988`); `git grep` for `RouteId` or `.id()` on a route state found nothing else in crates or examples. Delete it: no app job, and it is kept for a test. S. `RouteRevision` stays, because `examples/e2e/publication-progress/src/main.rs:544,585,626` uses it.
- S6. There are two hand-written LRUs: outbox `Lists` and `fava-events` `LruMap` (`crates/fava-events/src/lib.rs:425`). See R2. fava-router-outbox's copy goes in R2; hand the events one to the fava-events owner.
- S7. To check, not a finding. `Outbox::open_for` reads relay lists already held through a throwaway `local.watch` (`crates/fava-router-outbox/src/lib.rs:124-141`), while the long-lived `held` watch (`:66-69`) is keyed on `held_authors`, which gains the same pubkeys at `commit`. If `fava-subscriptions` delivers existing records when a live `authors` set grows, step 3 duplicates the held watch. I did not verify the delivery behaviour. Check it before deleting anything.
- Handoff, not routing: NIP-51 relay blacklist enforced at connection ("we gate there and refuse with "blacklisted relay, won't connect"", 2026-08-11 18:07, NMP). `git grep -n -i 'blacklist|blocked_relays' master -- crates` returned exit 1. This is for the relays reviewer.

## Summary

Counts, by each item's main verdict: SETTLED 6 (R1, R2, R3, R4, R5, R10), RULE-DECIDED 2 (R6, R9), OPEN 2 (R3b, R7), NOT-A-THING 1 (R8). Split verdicts: the crate half of R2 is RULE-DECIDED, and the hint-less `naddr` half of R6 is NOT-A-THING.

Order, smallest and independent first:
1. Spec-only: R9, R10.
2. Deletions: S3, S5, S4, S1, S2 together with R6 (all `fava-routing` or router surface, one plain change).
3. R2: 1000 entries and a crate LRU.
4. R1: indexers for kinds 0/3/1xxxx.
5. R3: cap recipients at 2 through `pick_relays`. If R3b is answered by then, apply it in the same change.
6. R5: re-run the design steps he ordered, then build `#p`/`#e`/`#q` routing on R3's `pick_relays`.
7. R4: the "still looking" fact on `RouterWork` and `RouteState`, then routed `is_terminal`. This also closes pad item 5 (finding relays). Run an Opus review first.
