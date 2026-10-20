# Resolution review: protocols

Reviewer's own pass over `docs/specs/protocols.md` at `master` 40187b4, the corpus
(`fava2-person.jsonl`, `predecessors-person.jsonl`), the `fava2/loose-ends` pad (`default.md`,
`questions-from-specs.md`) and the code of `crates/fava-follows`, `crates/fava-simple-groups` and
`crates/fava`. Every master fact below was read with `git show master:<path>` or
`git grep ... master` this turn.

### protocols Not-met 1: a scope reaches the protocol queries nested in the operation it scopes

Today: every protocol read takes `&Fava<P>` and subscribes under fava's shared defaults:
`follow_lists` and `follows` (`crates/fava-follows/src/lib.rs:12-29`), `saved_by`, `events_in`,
`state_of` (`crates/fava-simple-groups/src/lib.rs:227,265,287`). `Fava::scoped` returns a
`FavaHandle` (`crates/fava/src/lib.rs:146`), and none of these functions accepts one. `FavaHandle`
has `sign`, `publish`, `query`, `count`, `watch`, `subscribe` only (`crates/fava/src/lib.rs:323-370`):
no `scoped` and no `relays`, and `state_of` needs `fava.relays()` for NIP-11
(`crates/fava-simple-groups/src/lib.rs:293`).

His words:

> fava.scoped({ with_account: bob, use_cache: true, use_relays: true, relays: [relay1, relay2] }).subscribe(fava.query({ kinds:[0], authors: [fava_nip02::follows_for(bob)] }) (this scope applies to the two fava.queries inside the subscribe (i.e. fava.query kinds:0 and fava_nip02::follows_for.

2026-09-10 08:57, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. Later than, and changing,
the 2026-09-07 09:53 agreement that nested queries keep their own scope. Nothing later reverses it
(searched `nested|inside the subscribe|own scope` across both corpora).

> let follows = fava_follows::follows(&fava, me);             // Live\<BTreeSet\<PublicKey>>

2026-09-10 21:02, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. His own later
sample keeps master's shape: the protocol call receives the engine and returns a live set that
feeds the next subscription.

Verdict: SETTLED. The requirement is his; the mechanism is implementation (fava-scope A13 already says
it "is not chosen"), so the agent picks it.

Work: code, M. Make the protocol reads accept whatever the app ran the outer operation on, so the
same handle opens both queries:

```rust,ignore
let bob_scope = fava.scoped(Scope { account: Some(bob), sources: Sources { on_relays: Some(relays), ..Default::default() }, ..Default::default() })?;
let follows = fava_follows::follows(&bob_scope, Live::fixed([bob].into()))?; // runs under bob_scope
let profiles = bob_scope.subscribe(LiveFilter::from(Filter::new().kind(Kind::Metadata)).authors(follows))?;
```

Smallest shape: the reads take `&FavaHandle<P>`-like input through one small trait in `fava`
implemented by `Fava` (snapshot of defaults, as `default_handle` does today) and `FavaHandle`
(itself). `events_in`/`state_of` layer their fixed hosts on top of the caller's scope, which needs a
`FavaHandle::scoped` (the same verb, merged onto the handle's resolved scope), and `state_of` needs
the relay pool reachable from a handle. Depends on nothing; the simple-groups relays change below
touches the same functions, so do this first. Plain change, no OpenSpec needed. Risk: low; the
e2e apps `reactive-feed`, `relay-query-routing-explorer`, `replaceable-update`, `simple-groups`
call these functions and move with it.

### protocols Not-met 1 (hedged half): apps should not pass the engine into every protocol call

Today: every protocol read takes `&fava` (see above).

His words:

> we want to avoid having to pass around engine = ... in a million places beyond nip29 obviously

2026-08-12 11:37, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`. Said about Swift/Kotlin
bindings in NMP (`NMPRelayScope(nmp)` and `nmp prepare`).

> it's an implementation difference that should be fucking ironed out! nip25::react and all the other shit should be able to take the engine and do the publishing for the full experience

2026-08-17 21:09, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`.

His 2026-09-10 21:02 fava2 sample above passes `&fava` itself.

Verdict: SETTLED (no change). His latest fava2 sample passes the engine; the NMP concern was about
FFI bindings, which fava2 does not have.

Work: spec, S. Drop the hedged sentence from the not-met list; passing the handle (item above) is
the one argument a protocol read takes.

### protocols Not-met 2a: who saved a group is kept and exposed

Today: `saved_by` returns `Live<BTreeSet<SimpleGroup>>` and drops each list's author
(`crates/fava-simple-groups/src/lib.rs:227-249`). The contribution counting it needs already exists:
`Subscription::flat_map` keeps a value while at least one current match gives it
(`crates/fava-subscriptions/src/lib.rs:2470-2500`).

His words:

> 1. YES
> 2. YES
> 3. YES
> 4. YES
> 5. YES

2026-08-12 16:00, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`. Item 4 of the agent's list
was "Contributor lineage is preserved and exposed when meaningful—for example,
`SavedGroup.savedBy`." Said about NMP; no later message withdraws it (searched
`saved_?by|who saved|lineage|contributor` in both corpora: only this exchange).

Verdict: SETTLED.

Work: code, S. `saved_by` returns `Live<BTreeMap<SimpleGroup, BTreeSet<PublicKey>>>`: flat_map each
kind-10009 record to `(group, record.event().pubkey)` pairs, then fold into the map. Callers that
need the plain set feed `keys()` to `events_in`/`state_of`. Do after the several-relays change (the
key type changes there). Plain change.

### protocols Not-met 2b: malformed values stay visible through diagnostics

Today: `saved_by` and `followed_keys` skip unreadable rows silently
(`crates/fava-simple-groups/src/lib.rs:237-246`, `crates/fava-follows/src/lib.rs:83-89`). fava2 has
no diagnostics surface anywhere: `git grep -i diagnostic master -- crates` hits only a doc comment
on a publication store failure (`crates/fava-publications/src/lib.rs:794,798`). The raw lists stay
readable: `follow_lists` is an ordinary subscription (`crates/fava-follows/src/lib.rs:12-17`), and
any app can subscribe to kind 10009 itself.

His words: item 3 of the same 2026-08-12 16:00 "YES" ("Malformed values are excluded from typed
downstream results but remain visible through diagnostics"). Later, in fava2's predecessor:

> almost all code should allow for completely broken events and still work with them

2026-09-03 08:14, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. His example there
reads the followed keys "pubkey", "pubkey2" and says nothing of reporting the broken rows.

> an app could hand roll their own giftwrap and yolo it? Yes, of course!

2026-07-28 21:29, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`: an app can always read
and build any protocol's events itself.

Verdict: RULE-DECIDED. "Never invent product surface … to make a specification feel complete" and
"Build the smallest coherent product that satisfies the specification" (AGENTS.md). The malformed
row stays visible in the raw event that any subscription returns; that is the diagnostic. No
per-row report type.

Work: spec, S. Record in protocols.md that malformed rows stay in the raw list events, which the app
reads through `follow_lists` or its own kind-10009 subscription; remove the item from not-met.

### protocols Not-met 3: the first follow list, when none exists, is an empty event plus the addition

Today: `follow(base: &EventRecord, keys)` needs an existing list (`crates/fava-follows/src/lib.rs:52`);
the Design says "Following from no list is not possible" (protocols.md, Design, fava-follows).

His words:

> just an empty event (i.e. in the case of a .follow() it's just a new "add [ "p", .... ]" on top of an empty set) -- obviously that's encoded by the nip02 crate

2026-08-14 07:02, Codex session `019ffd16-bba9-78e0-a3b3-3cca78affd60`.

> we can just construct the event change on top of the best-known version at the time of publishing and hope for the best

2026-09-04 14:48, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. This drops rebasing onto a
later-found list, not the empty start.

Verdict: SETTLED.

Work: code, S. `follow(base: Option<&EventRecord>, keys)`: with `None` it builds kind 3 with empty
content and the `p` rows. `unfollow` keeps `&EventRecord` (nothing to remove from no list). Update
`crates/fava-follows/README.md`, the Design paragraph, and `examples/e2e/replaceable-update`. Plain
change; independent of everything else.

### protocols Not-met 4 and A9: a group has several relays; what defines "group1"

Today: `SimpleGroup { id: GroupId, relay: RelayUrl }`, one host; "Equal ids at different relays are
intentionally distinct" (`crates/fava-simple-groups/src/lib.rs:80-97`). `GroupReference::decode`
keeps only the first relay hint (`:172-176`); `state_of` keys each group by its one relay's NIP-11
key (`:345`).

His words:

> yeah, one thing though; I want to be able to provide multiple relays as part of a single group, since a group can, sharing the same h group id, be present in two relays.

2026-07-29 11:00, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> nip29 has special mechanics here though because the 39000 metadata event, for example, is "replaceable" but would be signed by different pubkeys, so the app would receive both; I think we can just let it up to apps to navigate divergences here on this stuff; we just surface the different versions each relay provides and let the app navigate it.

2026-07-29 11:10, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> yeah, B is the OBVIOUS answer.

2026-08-24 20:07, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. B: a group holds at least one
relay by construction, a first relay and any further ones.

> let group1 = simple_groups::new('group1', [relay1])

2026-08-26 12:20, Codex session `01a03df0-3ebc-7b82-97f3-f660b1d179e4`.

> does it talk about precisely how nip29 publishing can go and be part of multiple groups such that a user can say what defines "group1" from their perspective?

2026-09-03 11:22, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. The agent's reply in that
session read it the same way: naming "group1" is the library combining relay-local groups into one
value.

Verdict: SETTLED for the value: a group is its id plus the relays the app names for it, at least
one. "group1" from the user's perspective is exactly that value. OPEN for one sub-point: how a
saved-groups list (kind 10009, one relay per row) maps onto it (question below).

Work: code, M. `SimpleGroup { id, relays: BTreeSet<RelayUrl> }` built as
`SimpleGroup::new(id, first, more)`; `h` tag unchanged; `scope` and `events_in` use the union of
relays; `state_of` reports state per (group, relay) under each relay's own NIP-11 key, so divergent
versions surface side by side; `GroupReference` encodes every relay as a hint and decodes all of
them. Rename the field `relays`. Touches `crates/fava-simple-groups/src/lib.rs`, its tests, the
README, `examples/e2e/simple-groups` and `reactive-feed`. Do after the scope item (same
functions). Plain change.

Question: When one person's saved-groups list names the same group id at two relays (two rows,
`["group", "photos", "wss://a"]` and `["group", "photos", "wss://b"]`), should the library read it as
one group on two relays or as two groups? NIP-29 ids are unique only within a relay, so two relays
can host unrelated groups with the same id.

Recommendation: two groups, one per row. An app that knows they are the same group combines them
itself: `SimpleGroup::new(id, a, [b])`. This invents no rule the library cannot check.

### protocols A1: does a protocol crate offer a publishing wrapper (`group.publish`)

Today: neither crate publishes; builders return a plain `EventBuilder`
(`crates/fava-simple-groups/src/lib.rs:590-754`, `crates/fava-follows/src/lib.rs:52-81`).

His words:

> "Reacting inside a NIP-29 group breaks." => THAT'S TRUE -> WE NEED THESE EVENTS TO ALSO PROVIDE A NON-BATTERIES-INCLUDED-WE-WILL-PUBLISH-FOR-YOU. The publish function should be just a nice wrapper on the primitive that only constructs the event and returns it.

2026-08-17 21:34, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`.

> as another important note; we must be dilligently sure that there's one way of doing things; one way of signing, one way of querying, one way of publishing; all religiously exposed as primitives, flexibility is at the composite level

2026-08-19 21:01, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`.

> 2. Simple groups should return the event builder. Yes. That should likely be the norm.

2026-08-28 04:23, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`.

Verdict: SETTLED. The builder is the primitive and `fava.publish` / `FavaHandle::publish` is the one
publishing door; a crate-level `publish` would be a second one.

Work: spec, S. Close A1: no protocol crate publishes.

### protocols A10: `Group…` type names vs "simple groups terms only"

Today: `GroupId`, `GroupIdError`, `GroupReference`, `GroupMetadata`, `GroupUser`, `GroupRole`,
`GroupPin` (`crates/fava-simple-groups/src/lib.rs:37,76,115,372,389,411,418`), beside `SimpleGroup`
and `SimpleGroupState`.

His words:

> We currently have the simple groups, the name that it uses for symbols is just groups. And I think that's too confusing. Um, I think we should exclusively use simple groups terms.

2026-08-24 08:08, Claude Code session `cce992c3-cea6-4ec2-8bd3-19499ef52426`. The rename he then
had merged (first Fava commit `7be71f4`) turned `GroupMetadata`, `GroupAdmins`, `GroupRecords` and
the rest into `SimpleGroup…`; `git grep -E 'pub (struct|enum|fn) [A-Za-z_]*[Gg]roup' 7be71f4` minus
`SimpleGroup|simple_group` in `~/Work/fava` is empty.

> or maybe should the other modules be public and not re-exported? or maybe a mix? definitely having both fava_simple_groups::management::create_group and fava_simple_groups::create_group isn't right.

2026-08-27 11:12, Codex session `01a042e6-f7e8-7b51-a63c-b95bc82ec1cb`. He writes the functions as
`fava_simple_groups::create_group` himself, crate-qualified.

Verdict: SETTLED for types; functions stay.

Work: code, S (mechanical). Rename to `SimpleGroupId`, `SimpleGroupIdError`,
`SimpleGroupReference`, `SimpleGroupMetadata`, `SimpleGroupUser`, `SimpleGroupRole`,
`SimpleGroupPin`; keep `create_group`, `delete_group` and the other functions. Callers: the crate's
tests, `examples/e2e/simple-groups`, `reactive-feed`, README, protocols.md. No aliases. Do it
together with the several-relays change (same files).

### protocols A13: a group's relays in the builder, or supplied at publish time through a scope

Today: `apply(&group, builder)` adds the `h` tag and `scope(groups)` gives a `Scope` the app
publishes under (`crates/fava-simple-groups/src/lib.rs:754-786`). The builder cannot carry relays:
`EventInput` is `Builder(EventBuilder) | Event(Event)` (`crates/fava-publications/src/lib.rs:79-82`),
and a compile-fail doc test on `FavaHandle` pins that (`crates/fava/src/lib.rs:304-314`).

His words:

> 3. Nip29 should be appending the relays it wants to publish to and have those in the event builder. The .to(relays) at publish time must not be necessary.

2026-08-28 04:23, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`.

> * routing is always automatic *unless* the app specifies relays explicitly: fava.publish(builder.with_relays([relay1, relay2])) or fava.subscribe(Query(\<filter>....).with_relays([relay1, relay2]))

2026-09-06 21:17, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

> let's also $simplify and make things in a single $cohesive verb that fava-sign, fava-publications and all this shit receives for scoping things like:

2026-09-10 08:57, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`.

> ok, for now I want .scoped() to be the only way of doing this kind of thing.

2026-09-17 07:59, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. Said of the other ways to
set account and relays ("no only, via, account, etc"); the same session then defined
`sources.relays` as "from what relays to add a demand/publish to" (10:09).

Verdict: SETTLED. The later words (09-10, 09-17) make `scoped` the only way to name relays for
publishing and reading; relays on the builder would be a second door. The 08-28 goal (the app does
not name relays) holds: the crate supplies them, `fava.scoped(scope([&a, &b]))?.publish(event)`.

Work: spec, S. Close A13; in the Requested notes mark the 08-28 and 09-06 builder-relay words as
changed by 2026-09-17 07:59. No code.

### protocols A21a: a NIP-51 / lists crate first

Today: no lists crate (workspace members `crates/fava*` in `Cargo.toml`: none named lists or
nip51; `git grep -i -E 'nip51|nip-51|fava-lists' master -- crates` empty, while the same pattern hits
`docs/EXPLICIT_REQUIREMENTS.md:1238`). The pad's pending item 16 opens with "NIP-51 lists
(`nip51-lists`, `fava-lists`)".

His words:

> ALL those examples should be independent crates, whenever we want to support them, that provide that functionality like nmp-bookmarks, nmp-followset, nmp-mutes, etc, etc

2026-08-12 10:20, Codex session `019ff524-d366-7402-9195-71d530f8ebb8`.

> NO! bullshit! there MUST NOT BE A NIP-51 CRATE

2026-08-24 13:43, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`.

Verdict: SETTLED: there is no NIP-51 or lists crate, first or ever. Each list concept (bookmarks,
follow sets, mutes) is its own crate when wanted.

Work: doc, S. Rewrite pad item 16 without `nip51-lists`/`fava-lists`.

### protocols A21b: which further protocol crates to build

Today: two protocol crates exist, `fava-follows` and `fava-simple-groups` (workspace `Cargo.toml`).
`reply` and `repost` builders already live in `fava-publications`
(`crates/fava-publications/src/lib.rs:394,487`). `Kind::Metadata` appears only in event-store tests
(`crates/fava-event-store/tests/*.rs`). Signer encryption is absent
(`git grep -i -E 'nip44|nip04|nip46|RemoteSigner' master -- crates` empty; `fn sign` hits
`crates/fava-accounts/src/lib.rs:34`).

His words:

> don't you think tha a new architectural boundary should require EXPLICIT checking with me?

2026-08-29 17:51, Codex session `01a04e64-7a70-7f03-b3bf-963ee14d6b69`.

> * signer encryption, nip46 support are not to be done yet

2026-09-24 08:25, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`.

No fava2 message orders the next crates (searched `profile|reaction|mute|zap|bookmark|article|wiki|draft|nip-?17|nip-?25|nip-?57`
in `fava2-person.jsonl`: only kind-0 examples inside subscription questions). His 2026-09-07 07:46
list of what "a normal nostr application would use" names simple groups, publishing, reposting,
quoting and following, all of which exist.

Verdict: OPEN. A new crate is a new architectural boundary, which he reserved to himself.

Blocked by the parked signer work, whatever he picks: direct messages (NIP-17 needs NIP-44), private
mute items and encrypted items in any list (bookmarks, follow sets), drafts (encrypted content).
Zaps also wait on the pending HTTP work (LNURL). Not blocked: profiles (kind 0), reactions
(kind 7; "a fairly straightforward eventbuilder" in his words 2026-07-29), public bookmarks and
follow sets, long-form articles, relay lists (kind 10002, read today inside the outbox router).

Question: Should I build another protocol crate now, and if so which one first? Example of the
smallest one, profiles:

```rust,ignore
let profile = fava_profiles::profiles(&fava, follows)?;       // Live<BTreeMap<PublicKey, Profile>>
fava.publish(fava_profiles::set_name(&my_current_profile, "pablo"))?;
```

Recommendation: none until an app needs one; if you want one now, profiles (kind 0): every app shows
names and pictures, it needs no encryption, and it exercises the same read/edit shape as follows.
Reactions next (a builder plus a count).

### protocols A22 / verifier item: how a protocol crate registers its edit handling

Today: nothing registers: `git grep -n -i -E 'with_simple_groups|register' master -- crates/fava crates/fava-simple-groups crates/fava-follows`
is empty, while `git grep -n 'pub fn scoped' master -- crates/fava/src/lib.rs` hits line 146.
Edits are built on the best-known list when the app makes them (`crates/fava-follows/src/lib.rs:95-98`).

His words:

> Yes. Should we have some way of making simple groups fail loudly when something attempts to use it but the fava builder hasn’t called that with_thing?

2026-08-29 23:22, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`. About the first Fava's
edit handlers, which re-applied an edit to a newer list.

> the replaceable updates thing is something that is ok to design now so we have the flexibility to make that happen at some point; but it's not something we need to support out of the gate

2026-09-04 14:48, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`.

Verdict: NOT-A-THING. Registration existed only to find the handler that rebases an edit; fava2
does not rebase, so there is nothing to register.

Work: none (A22 already says this).

### protocols pad item 16 (rest): `count` not reachable via `fava`; `reply` does not accept a `Match`

Today: `Fava::count` exists (`crates/fava/src/lib.rs:265`) and `FavaHandle::count` (`:345`).
`git grep -n -E 'pub (struct|enum) Match' master -- crates` is empty, while
`pub struct EventTarget` hits `crates/fava-publications/src/lib.rs:125`.

Verdict: NOT-A-THING for `count` (stale). The `Match` half belongs to publications/subscriptions,
not protocols: there is no `Match` type to accept.

Work: doc, S. Delete the `count` clause from pad item 16; hand the `Match` clause to the
fava-publications reviewer.

### protocols parked: encrypted list items, private mutes, direct messages

Today: no encryption on `Signer` (`crates/fava-accounts/src/lib.rs:34` has `sign` only; nip44/nip04
search above empty).

His words: 2026-09-24 08:25 above ("not to be done yet").

Verdict: SETTLED (parked). Nothing in protocols reads or writes encrypted items until he lifts it.

Work: none now. The pad's "Blocked by parked" list already names these.

## Simplify / cohesion

- Two doors for a group's `h` tag. `SimpleGroup` implements `TagValue`
  (`crates/fava-simple-groups/src/lib.rs:102-109`), so `builder.tag_value(group)` adds it through the
  builder's one tagging door (A20); `apply(&group, builder)` (`:754-767`) does the same plus a
  duplicate check. Rule: "one way of doing things" (2026-08-19 21:01, quoted under A1) and AGENTS.md
  "delete superseded paths". Delete `apply`; callers use `builder.tag_value(group)?`. The duplicate
  check goes with it: two identical `h` tags from applying one group twice is the app's call
  ("if the developer calls it like that just send it to the relay like that", 2026-08-28 12:57).
  Callers: `examples/e2e/simple-groups/main.rs:373,527,531`, `crates/fava-simple-groups/tests/package.rs`,
  README. S.
- Doc drift: `GroupReference` has two stacked summary lines (`crates/fava-simple-groups/src/lib.rs:111-113`).
  Keep one. S.
- A follow edit's base list and its signer are chosen separately: the app fetches a list with
  `follow_lists`, then publishes under whatever account the scope names
  (`crates/fava-follows/README.md:15-19`). Nothing ties the list to the account that signs. Once
  the reads take the handle (not-met 1), `follow` could read the handle's account's best-known list
  itself and fall back to an empty one (not-met 3), replacing today's `follow(&base, keys)` rather
  than adding a second call. A design change: needs the Opus review before it goes anywhere; not a
  question for him yet.
- Current-account boilerplate repeated in both READMEs and `examples/e2e/reactive-feed/main.rs:532-535`:
  `fava.accounts().live().map(|a| a.current().into_iter().collect::<BTreeSet<_>>())`. Not a second
  door (A2 decides the current account is an ordinary live set); noted only as DX. No work unless
  accounts adds a `current` live set of its own.
- No test-only API, dead code or compatibility code found in either crate: every public item has a
  caller in `examples/e2e/*` except `GroupReference`, `GroupPin`, `create_invite`, `join_request`,
  `leave_request`, `update_pin_list`, `delete_event`, `delete_group`, `remove_users`, which only the
  crate's `tests/package.rs` calls (`git grep -l -F <name> master -- examples crates/fava-simple-groups/tests`). By the standing rule "library callers are apps" they stay; the
  simple-groups e2e app is where they should be exercised.

## Summary

Counts: SETTLED 10 (scope reaches nested reads; engine passing; who saved; first follow list; several
relays / "group1" value; A1 no wrapper; A10 names; A13 scope not builder; A21a no NIP-51 crate;
parked encryption), RULE-DECIDED 1 (malformed rows: raw event is the diagnostic), OPEN 2 (A21b next
crate; the 10009 same-id-two-relays sub-point of A9), NOT-A-THING 2 (A22 registration; pad `count`
clause).

Order for the SETTLED/RULE-DECIDED work, smallest and independent first:

1. Spec/doc edits: close A1, A13, A22-hedge, diagnostics; rewrite pad item 16 (no lists crate, no
   `count` clause). S.
2. `follow(Option<&EventRecord>, keys)` (first list). S, independent.
3. Delete `apply`, fix the duplicate doc line. S.
4. Protocol reads take the handle; `FavaHandle::scoped` and relay-pool access for `state_of`. M.
5. One simple-groups pass: several relays per group, per-relay state, all relay hints in
   references, `Group…` type renames. M. After 4.
6. `saved_by` returns who saved each group. S. After 5.

All plain changes; none needs an OpenSpec change.
