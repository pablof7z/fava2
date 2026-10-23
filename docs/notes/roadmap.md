# Roadmap

**Derived by an agent from the user's words; not a ledger.** Quotes are verbatim and stamped.
Everything under "Proposed order of work" is a proposal (an assumption), not the user's decision.
The ledger is `docs/EXPLICIT_REQUIREMENTS.md`; the product as designed is `docs/specs/`.

**Ingestion implementation (2026-10-21).** The user authorized the nonblocking worker and
replacement of broad event facts. fava-events handoff frees producers; fava-events owns Nostr interpretation, the
cache owns additive storage and targeted indexed metadata, fava-observations owns direct held updates
and deletion-only no-refill, and fava-event-store-sqlite owns transactions. Parsed typed SQLite event
storage and separate event–relay tables remain a later slice. The single fava-events worker
and exact deletion-index representation are numbered agent target choices, not quoted user
requirements. See [fava-events](../specs/events.md) A40/A44, [fava-event-store](../specs/event-store.md)
A42 and [fava-observations](../specs/observations.md) A9. Active-filter matching optimization
remains separate discussion. The older proposal/order below does not reinstate replaced inline input,
broad facts, global ingestion locking or deletion-triggered refill.

**Scoped query correction (2026-10-20), implemented separately.** fava-events now combines coherent
query results from the cache and installed fava-publications; both sources expose
`query(filters) -> Vec<EventRecord>`. fava only wires the callback. Stored-history premerge is
removed from fava-events. The 2026-10-21 slice replaces the broad metadata envelope with targeted
reads and explicit replaced/removed IDs, preserving cache-failure isolation and all unfinished
publication relationship context before filtering. Loading publication intent remains silent.

Two facts frame all of it. The user's request behind this note (this session's brief, not a
stamped message): SRP, simplicity and very clear boundaries are fundamental, and what they
explained in the earlier repositories must shape the buildup, roadmap and design of fava2. And
the dates: messages before 2026-09-03 come from the predecessors (NMP, then fava); fava2 starts on
2026-09-03. The predecessors' words continue to hold for fava2 only where they state a general
direction; feature lists from them are history.

## 1. His stated priorities and order

### 1.1 fava2 (from 2026-09-03)

> I want you to set up a new directory as a sibling of the Fava repo. Call it Fava two because clearly you are too useless. …

2026-09-03 06:29, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`. The restart.

> … The idea is that I'm gonna start with a rewrite of all this fucking bullshit from a complete MVP standpoint, only focusing on what I wanna be able to do as a consumer of the fucking API.

2026-09-03 06:33, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`. Order of work: the consumer's API first, as an MVP.

> bootstrap it at a very high level part in ../fava2/SPEC.md -- don't add too much, let's work iteratively on it

2026-09-03 07:32, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`. Pace: iterate, do not front-load. The named file was later replaced by `docs/specs/`.

> The goal is to simplify the design a lot. What’s the smallest surface that satisfies most if the cases. Less rigidity. Less surface. Less checks. A LOT LESS BULLSHIT MACHINERY TO Satisfy INSANE COMPLETELY UNREALISTIC CASES. KISS

2026-09-03 06:17, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`. Design direction after repeated over-complication.

> bias towards simplicity, bias towards deleting things, doing less things, supporting less things

2026-09-03 08:11, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. Design bias for the fava2 spec.

> it doesn't matter about outside consumers -- it shouldn't mention antything one way or another -- clean design is always the north start regardless of whether there are consumers or not. Complete fixation on clean design at all costs. breaking doesn't expire.
> …
> concurrency and performance are also important and should also be considered and weighted.

2026-09-03 08:30, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. Spec direction.

> the current spec.md is missing a lot of nuance; I would say bsasically MOST of the nuance.
> does it even say how PRECISELY grouping subscriptions works at the relay level? what is the exact algorithm? I explained this very carefully in conversations
> does it talk about precisely how nip29 publishing can go and be part of multiple groups such that a user can say what defines "group1" from their perspective?
> 
> if you consider this done then this is brutally lacking

2026-09-03 11:22, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. Spec completeness: capture the nuance he already explained; this is the source of the task behind this note.

### 1.2 Priority rules carried from the predecessors

**Structure before features.** The order he set for NMP: settle architecture first.

> are you taking into account ALL github issues or just looking at stuff related to chirp web? I want us to settle all the architecture / migration stuff, not work on surface stuff!
> …
> shipping any single app can wait until architectural shifts is settled!

2026-06-27 21:10, Codex session `019f07f2-e06d-7bc3-b23e-1c9d25234ffc`. NMP.

> to be clear -- determinigin this IS the priority; nothing matters until this is settled, so fucking focus ONLY on this!

2026-08-16 12:25, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`. About breaking the large crates into owners with clear responsibilities (the SRP goal, next quote). Predecessor.

> what I'm saying is that these massive things are doing a million responsibilities, mutating state all over the place, massively coupled, with all imperative programming everywhere, and breaking these into clearly defined interfaces with clear boundaries will highlight horrible unnecessary coupling, state ownership and all shit like that; it's not a matter of removing dependencies, it's a matter of clearly stating what owns state, what mutates it, where pure functions can live, and all shit like that

2026-08-16 12:25, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`. Predecessor.

> … Each fucking crate should concern itself with what it fucking does, not with the rotation of the axis of the fucking earth!!!

2026-08-24 13:40, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. On fava-simple-groups; he asked for it to be generalized to every crate.

> your Gist about the refactor is totally focused on LOC reduction; that's more like a vanity metric, LOC going down is a sign of progress, but it's not the real interesting part -- what we want is simplification of the codebase, improvement of architecture, SRP improvements, reduction of coupling and any of those proper architecture engineering stuff. …

2026-08-14 07:36, Claude Code session `40665f42-8c2b-490e-84f9-835e5efe2bbd`. Measure responsibilities and coupling, not lines or open PRs. Predecessor.

**The right change, not the smallest.**

> I NEVER want the "smallest" change. I ALWAYS want the "right" change (remember this right now) and launch an opus explorer to detemirne what is the right architecture.

2026-05-27 12:03, Claude Code session `9e632bcb-fecc-4cda-a228-9a09e8db07ed`. NMP. This pulls against "smallest surface" (2026-09-03 06:17 above) and against the repo rule "smallest coherent product"; the two are about different things (a change versus the product surface) and (the agent's reading) he has not reconciled them. Recorded as ambivalence.

> we should focus on painting the north star we want and some first steps that move us in that direction; we can't plan the entire trajectory that will get us to the north star -- that's not realistic -- we just need to know when we're moving in the rigth direction and plan one or two steps or 5 in the right direction at each point

2026-06-28 15:49, Codex session `019f0dc3-5b56-79d1-a14b-5746c93e5879`. NMP. Sets how far ahead to plan; this note follows it.

**Land small and often.**

> very important that we don't end up with a massive refactor; we want to move things in the right direction, and at the right time / with the right sequence -- not create one massive refactor or a massive PR that attempts to completely changes the entire project and that becomes an impossible-to-land massive refactor -- small, contained PRs that do one thing right and move the codebase in the right direction for the win!

2026-08-13 20:34, Codex session `019ffcc9-3998-74f0-871d-50085de385d7`. Predecessor.

> dont allow your PRs to continue to grow in responsibilities and scope; if things need fixing track the issue, land the PR and fix in a followup

2026-08-13 21:10, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`. Predecessor.

> the more you allow a repo to accumulate unmerged work, the less likely it is to ever be able to be merged -- this is a very important you need to learn right now

2026-08-25 10:57, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. About unmerged work in fava.

> … it's completely acceptable if master's CI is red/broken for a while -- there are no external consumers so it's ok to be pragmatic and take such a shortcut if it will lead to avoiding unnnecessary ceremony just to get to the same destination.

2026-08-13 22:08, Claude Code session `40665f42-8c2b-490e-84f9-835e5efe2bbd`. Predecessor.

**Rust first; other platforms later.**

> focus only on the rust part, let the swift/kotlin shit break away; I need rust to be workable as soon as possible

2026-08-19 07:47, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. Predecessor.

> I still want all the stuff, cross platform, delta based publishing (i.e. "follow bob" example), but the current codebase is severly broken

2026-08-19 19:35, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. The cut platforms are still wanted eventually. fava2 is Rust only today (product.md A1).

**No compatibility, breaking is free.**

> just fyi, and you should make sure this is in agents.md, there are no public consumers and we are in the very early stages of designing fava -- so we SHOULD lean in on breaking interfaces and NEVER concern with changing architecture, design, interfaces, expectations, etc

2026-08-24 11:12, Pi session `01a03328-c6ea-7df1-8318-c9c91d0bc632`. fava.

> no legacy! NEVER ANY LEGACY!!!

2026-06-30 07:53, Codex session `019f177c-e16c-7f13-9deb-a9206ab23bcb`. NMP.

> "temporary"... there's that fucking word again... "temporary".... also known as "technical debt because I'm too lazy"

2026-06-30 09:26, Codex session `019f17c6-74bc-74d1-8342-f5c4b7459b46`. NMP. No temporary solutions.

**The consumer's experience is the test.**

> recall the WHOLE point of what we're doing here is to ensure that making a client using fava is a good developer experience; any blocker should be an immediate stop; not building machinery around fava problems

2026-08-24 06:32, Claude Code session `00cd6715-1178-49ba-b832-935778b5f1c0`. fava.

> … so when building e2e apps we must not only check that things work as we expect, but also that the e2e app doesn't need to do any unnecessary ceremony, bend over backwards to accommodate some unconfortable design, or that we ask the app to do things that fava should provide its users. …

2026-08-27 20:50, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. fava.

> That’s way too big of a surface for a single e2e app.
> 
> It should just be account and stuff immediately related to it like publishing publishes with the right account, queries get automatically recompiled when the account switches if it’s using a $currentPubkey reactive in the filter, stuff like that.

2026-08-30 11:46, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. Order of e2e apps: one small vertical per area, starting with accounts (he had said "Let’s do one for everything account related", 2026-08-30 07:37).

**Offline-first stays; disk-fault protection does not.**

> no, the offline-first part *is* needed, stuff like that *is* important, what we dont need to obsess over is this "faulty disk protection" and shit like that

2026-08-18 20:35, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. Predecessor.

### 1.3 Feature scope he answered (predecessors, in time order)

> yes blossom, no marmot, wot yes (ideally with the ability to just hook it to any query as a post-facto filter [i.e. filter without an authors filter and then filter by any given closure]), search yes, event sorting by some criteria (i.e. "I'm going to filter to show a feed with people I interact with most often first, and then chrono"), wallet/zaps/nutzaps EXPLICITLY not until v2 is complete and totally done and proven. Same for DMs. negentropy yes. NIP-42 auth (with policy, the app should be able to say auto-auth for relays the user likes in some way (i.e the user explicitly added them) and ask the user whether to auth for unknown relays)

2026-07-11 04:59, Claude Code session `fc712473-8d8b-4d5f-86cd-61b78dbc8b41`. NMP v2 capability list. Later changed for blossom, negentropy and (in fava2, 2026-09-15, quoted in the specs) NIP-50 search; see section 2.

> I want nip29, don't fucking cut it

2026-08-19 09:08, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`. Predecessor.

## 2. Later, parked, not wanted

### 2.1 Changes of direction (both statements, later one holds)

Marmot and MLS: first in scope, then dropped.

> Marmot/MLS and NWC+zaps are in scope for v1 -- I think that decision has already been made an largely executed?
> …
> wasm stuff is deferred post v1 …

2026-05-29 07:52, Claude Code session `42908d3a-983a-40e5-a8b0-917a990310e6`. Earlier statement (NMP).

> … 3. I don't really care about marmot/mls -- I should never have opened that door, at least not until a lot later …

2026-07-10 20:08, Claude Code session `fc712473-8d8b-4d5f-86cd-61b78dbc8b41`. Changes the earlier one: Marmot is out ("no marmot", 2026-07-11 04:59, section 1.3).

Zaps and NWC: in v1, then out, then not until the rewrite is finished.

> move any zap work to post-v1 -- update product specs about this -- whatever we have is ok, but we don't need it right now. …

2026-06-11 21:19, Claude Code session `da6b1d73-e1c8-4765-8ac7-056aa90fc154`. Changes the 2026-05-29 statement above.

> I don't want zaps in v1, I dont want nwc in v1 -- and I don't want NIP-96 support ever (not planned, only blossom) …

2026-06-28 10:29, Claude Code session `22382511-5120-4553-b3b7-140fa9e55678`. Same direction. Wallet, zaps and DMs wait for the rewrite to be "complete and totally done and proven" (2026-07-11 04:59, above).

Blossom, negentropy and NIP-68: wanted, then deleted.

> blossom is not post-v1 -- it's part of v1 -- and you need to merge the two external prs too

2026-06-14 18:01, Claude Code session `2e5449b9-15e0-4d80-98a7-5281bda701d6`. Earlier statement; "yes blossom" again on 2026-07-11.

> send a subagent to delete:
>
> * negentropy all together
> * blossom support
> …

2026-08-19 08:31, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`. Changes the earlier statements. He added "kill nip68 too" at 08:33 in the same session.

> …REQ-HIST-002: let's not do any automatic negentropy, at least not for now; apps that know they need to do a lot of syncing can explicitly demand negentropy syncing.…

2026-08-19 19:10, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. The negentropy position that holds now: explicit only, never automatic.

Semantic operations: kept, then killed.

> no, delete the semantic shit -- I changed my mind and already told the other agent and it has already been deleting semantic shit

2026-08-19 09:03, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`. Changes the earlier decision to keep them.

Platforms: web and TUI skipped, wasm out of v1, Android slowed.

> skip the web part, we can focus on the ios and android for now

2026-05-25 08:04, Codex session `019e5543-1d4b-7591-9a21-76cbb8bfde3b`. NMP. Reversed the same month's "FULL web client" demand.

> don't spend too much time on the android stuff as I have many revisions to how this shit should work, maybe create #nmp/android so we can discuss there with other agents (on the $mosaico fabric, I mean)

2026-08-12 11:14, Codex session `019ff470-44ba-7d70-bc8c-2d1b6c90d514`. Reverses the push to land Android work the same morning.

> write the UI stuff as a proposal -- we'll work on that later

2026-07-11 20:12, Claude Code session `fc712473-8d8b-4d5f-86cd-61b78dbc8b41`. UI components parked as a proposal.

### 2.2 Parked, to do later or only if easy

> …we should focus on the rust part, ignore the ffi, swift, kotlin stuff until we are able, and IF we are able (I seriously have my doubts we can salvage this codebase), to clean things up, remove all the churn. …

2026-08-19 15:05, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`. Predecessor. Bindings are parked, not dropped for good.

> …If I remember correctly we had an idea of allowing an app to say “publish this as bob, send it through Alice’s authed relay connection” though that kind of stuff is very very narrow and can be delayed if it’s hard to do

2026-08-31 21:26, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. fava.

> … capture it as something to revisit in the future, but, pragmatically, this is so unimportant it shouldn't delay anything

2026-08-31 10:39, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. The obscure case of one shared socket authenticated as two accounts.

> point 1 about making gave up cover never-reachable relays a follow up, not something we'll do in this effort

2026-08-15 09:35, Codex session `01a004ac-cef7-7510-9b86-60f16261e891`. Predecessor.

> … This whole ids query thing I'm exploring here is BRUTALLY less important than the previous thing we were talking about btw and if it doesnt line up it's probably not worth changing it (yet, if ever) -- I'm mostly just curious

2026-08-15 11:45, Pi session `01a004d2-23ed-71c4-899e-fe38cde3653f`. Predecessor.

Also parked in fava2, quoted in the specs (see the "Requested, not met by master" lists): signer encryption and NIP-46 "are not to be done yet" (2026-09-24), which holds back the per-capability signer checks and NIP-04/NIP-44 in [fava-accounts](../specs/accounts.md), and direct messages, private lists and drafts in [Protocols](../specs/protocols.md).

### 2.3 Not wanted, delete

> … Actually completely delete the whole apps/canary directory (in a sonnet agent, commit to main right away; I no longer want it, and delete any reference to it anywhere in the repo) …

2026-08-31 14:37, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. The canary app; e2e apps are built from scratch instead (2026-09-02 22:04, same repository).

> Remove that; I don’t need it anymore. Nor the list of symbols it adds in the readme (remove it from all the readmes) and commit in main

2026-08-30 05:11, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`. Reverses the 2026-08-24 08:44 request for generated symbol tables in READMEs.

> …I DONT WANT A SINGLE FUCKING CI FUCKING BULLSHIT TO RUN UNTIL I FUCKING SAY SO!

2026-08-15 18:23, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`. Predecessor. He asked to delete the CI scripts, not disable them.

> this is 100% not needed. 100%. Complete deletion. Any type of "persistence error" is completely fine to just lose the data.

2026-08-18 20:29, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. Predecessor. Machinery for a failing disk is out.

> The redb schema persists receipts, so
>   it needs a version bump and a read path for the old shape => I said no more schema versions -- it's all version 1 until any of this crap is usable! very far from it

2026-09-01 14:49, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. fava.

> … This must COMPLETELY BE REMOVED, and AGENTS.md MUST BE CAREFULLY INSTRUCTED TO NEVER ADD ANY BULLSHIT SECUIRTY GUARDRAILS AND FUCKING RETARDED SHIT LIKE THIS!!!

2026-08-29 06:05, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. fava. About a guard on test keys.

> … if those stupid limits are there because of some stupid rust thing that requires having some limits, I'm fine with keeping them I would rather we don't but ok, whatever, if we must keep them, we keep them -- but if we can get rid of them that would be a lot better. …

2026-08-26 13:30, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. Invented size limits.

> … the "regroup" concept; I never asked for that -- I really wouldn't mind completely dropping support for that altogether if it simplifies things

2026-08-31 16:32, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. Then, in the same session, the part he keeps:

> … what I DO want to keep, what we MUST keep, is if the first subscription hasn't executed yet (since there's a debounce for it), and the second REQ comes in, they should execute as one …

2026-08-31 16:39, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. Joining queued and identical requests stays; closing and reopening a running subscription to widen it is what he would drop.

## 3. Proposed order of work (proposals, not his words)

This is a historical planning sequence, not a current unfinished-work checklist. Source-presence
statements below describe the original review snapshot; the owner specs record current contracts.

Built from the "Order" and "Summary" sections of the fifteen resolution reviews, which sort each
requested item as settled, decided by a standing rule, or open. Only settled and rule-decided items
are ordered here; open items are in section 4. Each proposal names the area review (a file
`resolution-reviews/<area>.md`), its size (S small, M medium, L large) and the words or rule behind it.
Sizes and dependencies are the reviews' estimates. Master facts below were checked with
`git grep` on `master` on the day of writing; nothing here is built unless named as present.

Working rules behind the order (repo rules, `AGENTS.md`): decide implementation order
yourself; do not let a change grow, land it and fix in a follow-up; keep nothing just in case and
delete dead code without asking; add no compatibility code; one way to do a thing; fix tooling
structurally. Each phase below is a set of plain changes, each landed on master before the next.

**P0. Docs and dead files (S, no code risk; no dependencies).**
Close the settled items in the specs (accounts, product, protocols, publications, scope,
subscriptions, verification) and delete the pad lines they answer. Delete what nothing uses:
`experiments/`, `spikes/`, `notes/`, the five root `API-*.md` files, `after-numbers.md`; the
`autonomous_relay` test target and the
`unset FAVA_TEST_RELAY_URL FAVA_READ_RELAY` line in `docs/testing.md` (line 28) (verification review). Checked on master: all of these exist today
(`git ls-tree` shows `experiments`, `spikes`, `notes`, `after-numbers.md`,
`crates/fava/BUILD.bazel` naming `autonomous_relay`). Basis: "Keep nothing just in case"
(AGENTS.md); the user's 2026-08-30 05:11 and 2026-08-31 14:37 deletions above.

**P1. Deletions that need no design (S each, independent).**
1. Relay AUTH: delete the `generation` field and the challenge-replacement guard, and the check on the AUTH event the signer returns (authentication and relays reviews). Basis: "You mean not using meaningless words like “generation” yes I want that done" (2026-08-31 21:26) and "Rather under validate than over validate. Always" (2026-09-02 05:12). Master: `generation` is present in `crates/fava-relay/src/relay.rs`.
2. `Events::query` (fava-events review). Basis: "remove" (2026-09-14 16:24). Master: present in `crates/fava-events/src/lib.rs`. `Events::count` is gone with all counting (2026-10-22).
3. NIP-50 leftovers in the store's conformance suite and benchmark, and the strips in `fava-events` and `fava-subscriptions` (event-store, events, fava-subscriptions reviews). Basis: "completely remove from everything anything related to nip-50 search" (2026-09-15 15:06).
4. `RelayReply::eose` and the per-relay status rework (subscriptions and relays reviews; M for the status rework). Basis: repo rule "add no compatibility code" (AGENTS.md). Master: `pub eose: bool` is present in `crates/fava-subscriptions/src/lib.rs`.
5. `Fava::log_in` and the eleven other account passthroughs (fava-accounts, fava, e2e-apps reviews). Basis: "remove the seocnd door, fine" (2026-09-24) and one way of doing a thing. Master: `Fava::log_in` is present in `crates/fava/src/lib.rs`.
6. `AccountError` becomes an `Error` with `Display` (fava-accounts review). Master: no `Display` or `Error` impl for `AccountError` was found in `crates/fava-accounts/src`.
7. `Scope::resolve`, `Scope::new` and their tests; `SqliteEventStore::open` and its refusal tests (scope, fava-event-store reviews). Basis: no API kept for tests. Master: `Scope::resolve` is present.
8. Old-format refusal tests, the fixture and the `"reasons"` assertion (product, verification, fava-publications reviews). Basis: "I said no more schema versions" (2026-09-01 14:49, above).

**P2. One door per thing (M; after P1).**
1. Acting account recorded on a publication and passed to `Relay::send`; unscoped reads resolve to the current account; send-connection choice by acting account; delete `Conn::Author` (authentication review, items 4 and 5). Basis: "Eliminate ALL other ways of specifying an account other than fava.with_account(bob)" (2026-09-03 06:11).
2. One signing door: `FavaAccounts::sign` returns one owned future, forwarded by `Scoped::sign`.
   The builder input resolves its author before finalization; a finalized unsigned input keeps its
   author, fields and ID. This replaces the former immediate call and retained-request interface
   ([fava-accounts](../specs/accounts.md) A6, A21–A22; 2026-10-23).
3. Done: `Fava::builder(Stores { event_cache, unpublished_queue }).transport(..).auth_policy(..).build()` is the one constructor; `Fava` has no store type parameter; `Fava::publications()` returns the snapshot. Left for item 5: `auth_policy` takes one policy; the ordered list (asked one by one, first decision wins) needs the chain there, and item 5 must walk it inside `fava-relay` and give `Relay::with_authentication` the ordered policies, not add a public chain type beside the builder.
4. Protocol helpers take the scoped handle, so a scope reaches nested reads (protocols, scope, fava-subscriptions reviews). Basis: 2026-09-10 08:57. The mechanism is open (section 4, item 8).
5. Shipped auth policies and the policy chain (authentication review, item 7; independent, any time). Master: only `Decline` exists.

**P3. Behavior the specs already require (M; independent unless noted).**
1. An exclusive scope also shows the app's own events, and publish destinations are limited to the exclusive relays (fava-scope review; S). Basis: "3 y" (2026-09-11 18:11).
2. A broader open filter covers a narrower new one (relays review; S-M). Master: `covers` in `crates/fava-relay/src/relay.rs` handles one differing set field only.
3. The first contact list or group list when none exists (protocols review; S). Master: `fava_follows::follow` takes a base `&EventRecord`.
4. Several relays per group, and `saved_by` returns who saved each group (protocols review; M, after P2.4). Master: `SimpleGroup` holds one host relay.
5. Routers report "still looking", and a routed publication ends only when they finish (routing and fava-publications reviews; M). Basis: 2026-09-07 10:32 "we don't say "its done publishing" until we have a finished result from the routers".
6. Indexers for kinds 0, 3 and 1xxxx; recipients capped at two relays; `#p`/`#e`/`#q` routing on the same picker (fava-routing review, in that order).
7. A copy of a held event is compared by signature and not verified again; `save` reports nothing (events and fava-event-store reviews; M). Basis: 2026-09-14 13:16. Master: `save` still returns a `Retention` per input.
8. The store's binary form, measured against JSON with about a million events (fava-event-store review; M). Basis: his NMP direction on the store (2026-07-12 21:08 and 2026-07-13 07:45, predecessor, not quoted in the specs).

**P4. Proofs (M-L; after the code they exercise).**
1. Convert the remaining app groups to vertical REPLs, one change each (e2e-apps review; L). Basis: 2026-08-27 20:24. Each app's README follows the `account` README: a session, then the Rust.
2. Live tests always run; README samples compiled as doctests; worktrees share one Bazel disk cache; Bazel as the one runner (verification review). Master: `tools/bazelw` exists; the two `autonomous_relay` tests run only when an external relay URL is set.

**Also in the reviews, not ordered above.** Settled or rule-decided items I left out; read the
review before building: events (`Watch::current`, `WatchOptions.sources`, O(1) LRU, matcher without
`e`/`p` cases; `resolution-reviews/events.md` steps 1 and 3); publications (owner-failure machinery,
`published()` with a default rule, persist only unpublished;
`resolution-reviews/publications.md` steps 3-8); relays (NIP-11 cap, backoff cap, `is_same`,
`with_reply_timeout`, `ReqState` rework; `resolution-reviews/relays.md` steps 2-7); routing deletions S1-S5 and
the 1000-entry LRU; e2e-apps (`FavaPublications::new` takes the runtime once); misc (AGENTS.md edits,
`.symbol-gate/policy.toml` roots, replace `notes-*.md`); product (nextest fail-on-leak,
`pad-19a` file splits); verification (`//:all`, build-parity script).

**P5. Last and alone (they conflict with every open branch).**
Split `relay.rs` into connection handling and REQ sharing (relays review, A34); regroup crate folders by purpose (fava review, step 5; 2026-09-07 08:58). Master: no `crates/stores` path exists; crates are flat.

Why this order: P0 and P1 shrink the surface every later change touches, which is his
"delete first" bias; P2 removes duplicate doors before behavior is built on them; P3 is behavior
already specified; P4 proves it through the consumer; P5 is mechanical churn. The order inside a
phase follows the reviews' dependency notes, not urgency; the reviews found no item that needs him
before P4, except the open questions below.

## 4. Open questions only the user can answer

Each is an `Open` item; the review for the area holds the example and the recommendation.

1. Account or session as the name of the acting identity (accounts). Recommendation: keep "account".
2. When a subscription has the cache off, are the events its relays send still saved (scope, event-store, events)? His words say no; doing that costs a second home for the replacement and deletion rules.
3. Should an unsigned note reach subscribers through `fava-events`, as said on 2026-09-15, or blended in one level up as master does (fava-events)?
4. When a relay sends a forged event, should the app only see the fact per relay, or should fava2 stop using that relay (fava-events)?
5. Does an app ever show a signed event it got another way without publishing it, so `Fava::accept` stays (fava-events)?
6. Does the cache store get the whole scope or only the list of relays a read is limited to (event-store)?
7. A scope with "use relays", no relay named and routing off: should `subscribe` fail (scope)?
8. Must the app pass the scoped handle to the follow-list helper, or does the scope reach it on its own (subscriptions)?
9. How long before a publication gives up on a relay that never answers, and what does the app then see (publications, relays)?
10. Is the author's own note sent to all of their write relays or capped at two (routing)?
11. The "why this relay" text: now or when an app needs it (routing)?
12. A relay that accepts 20 open REQs: does the 21st wait or is it sent anyway (relays)? And the meaning of "never_auth_to_blocked_relays_from_follows": his own blocked list or relays his follows blocked (authentication; optional).
13. One saved group id at two relays: one group or two (protocols). And whether to build another protocol crate now, and which first (protocols; a new crate is a boundary decision he reserved).
