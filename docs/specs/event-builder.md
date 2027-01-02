# fava-event-builder

The event-construction DSL and JSON draft input. `fava-event-builder` finalizes drafts into the
`Event` owned by [fava-primitives](primitives.md), which owns canonical id calculation. The
consumer contract is in the [README](../../crates/fava-event-builder/README.md).

## Requested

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

2026-10-26, current Codex conversation; exact session and UTC message time unavailable. The user
decides the crate boundary after an agent recommended keeping `EventBuilder` in
`fava-primitives`. The code is illustrative syntax. This replaces `primitives.md` A3's builder
ownership and constructor shape. The authorized work starts with documentation.

> EventBuilder::from shouldn't parse the json; it should just receive a json object -- is that possible in rust?

2026-10-26, current Codex conversation; exact session and UTC message time unavailable. This
corrects the agent's JSON-text interpretation in A3: the caller supplies a JSON object, and
`EventBuilder::from` does not own text parsing (now `EventBuilder::try_from`, A3).

The agent offered to implement the defined JSON-object contract; the user authorized it:

> do it

2026-10-27, current Codex conversation; exact session and UTC message time unavailable.

> A previous agent produced the plan below to accomplish the user's task. Implement the plan in a fresh context. Treat the plan as the source of user intent, re-read files as needed, and carry the work through implementation and verification.

2026-10-27, current Codex conversation; exact session and UTC message time unavailable. The plan
was an agent's; the user directed that it be implemented. For this crate it asks for output-only
`Serialize` showing `kind`, `content`, `tags` and `created_at`, always present, with an absent
kind and creation time as `null`, and no new setters. The e2e REPL prints a draft with
this serialization; its field edits are replaced by this crate's methods (designed 2026-10-28)
([E2E apps](e2e-apps.md) A68, A73). Semantic tagging of
accounts and events (`p`, `e`, `a`, author tags) belongs to this crate (A8); the request for it
follows.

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

2026-10-27, current Codex conversation; exact session and UTC message time unavailable. The code
is illustrative syntax. `tag_pubkey` and `tag_event` are built ([Design](#design), A8 to A12), and
so is the reply to a kind 1 note (A13) and the NIP-22 comment on any other kind (A14); content
references are built too (A15), in the macro shape the user chose below.

An agent offered Rust forms for the content call, since Rust has no variadic methods. The one it
recommended, closest to the requested call, was a template macro with `{}` placeholders:
`.content(content!("hello {}, checkout this article! {} and this nice event {}", alice, &article,
&note)?)`. The user chose it:

> Template macro with `{}` placeholders (Recommended)

2026-10-27, current Codex conversation, relayed by the orchestrating agent; exact session and UTC
message time unavailable. The user's words are only the quoted choice; the proposal above is the
agent's.

Asked whether an e2e REPL script may assign to a finished event's public fields to build an event
that fails verification ([E2E apps](e2e-apps.md) A78), the user answered:

> 2. editing an event's public fields; let's keep that to event builder; let's just make it possible for event builder to set any field, including id, sig, etc, so I can do:
> $event = EventBuilder::from({ id: 'invalid-id', kind: 1 }).finalize(<pubkey>) -- since id is already set we skip it instead of computing the right id?
> $event.verify() // would be false
>
> we should also make it possible for event builder to start from an existing event like:
>
> $event1 = <some way in which I get an event that came from a subscription>
> $event2 = EventBuilder::from($event1).add_tag(["new-tag"]).finalize(<mypubkey>) --- ::from() here would get the event1's data, null id, sig, pubkey, and created_at, the rest stays the same; the finalized version would be a copy of the original event, adding the "new-tag" tag, etc

2026-10-28, Claude Code session `db811207-3f40-4f03-ae87-698c2e5b1d16`; exact UTC message time
unavailable. The code is illustrative syntax (`add_tag` is this crate's `tag`). A preset field is
kept by `finalize`; this changes the first request's "sets … pubkey and calls something to
calculate the id" to "when the draft has none" (A16 to A19). In the same session, about `Scope`
and the REPL's builder calls, the user said:

> yes, switch interfaces to whatever is rust-idiomatic

2026-10-28, same session ([fava-scope](scope.md), [E2E apps](e2e-apps.md)). The constructors
of A3 and A19 follow it.

> … and yes, I would imagine this stuff to be built on top of event builder so it inherits all the properties like finalize and whatever else it needs; is that possible?

2026-11-02 11:56, Claude Code session `7d04c8c2-9847-46b1-ab8c-cb7172c43e75`, of the list
primitive.

> "give no way to read or remove its tags." .... just fucking add them to event builder, ffs
>
> couldn't List inherit/extend EventBuilder, something like having its own finalize that does the relevant encryption if needed and then calls `super()` or something like that?
>
> the other option would be to simply have all this list support thing in the event builder itself

2026-11-02 12:22, same session, answering an agent's design that kept the list beside the builder
because `EventBuilder` has no tag reads or removal. The agent proposed the reads and removal here,
one trait here holding every setter once for `EventBuilder` and any wrapper, and list support kept
out of `EventBuilder`; the user answered "I agree with all this" (12:26). The proposal in full is
in [fava-nip51](nip51.md#requested). This crate's part is A22.

> I prefer option B

2026-11-02 12:35, same session. An agent offered two namings for the new reads: B renamed the
appending `tags(iter)` setter to `add_tags(iter)` so the reader is plain `tags()`; the other kept
the setters and named the readers `get_tags()`/`get_content()`. A23.

> a filter's kinds().... can't it just be a number or array of numbers? insstead of having to do kinds(Kind::from(<actual-number>)) -- is there any benefit from having that `Kind` type at all?
>
> no, I don't like it; is_*() functions should just be helpers or something; I dont want to fucking have to wrap simple numbers for no reason. and TEXT_NOTE and shit like that could just be constants like const KIND_TEXT_NOTE = 1....

2026-11-04, Claude Code session; exact id and UTC time unavailable; recorded in
[fava-primitives](primitives.md#requested) and decided in its A21. This changes the earlier
`kind(..)` text that assumed a `Kind` type (the `.kind(1000)` and `event_builder.kind(1)` samples
above are plain numbers): the builder's `kind` takes a `u16`, and kind names are the
`fava-primitives` `KIND_*` constants.

> can't it like inherit from EventBuilder so that if a new method is added to it `Profile` automatically gets it?

2026-11-05 14:31, Claude Code session `9417d933-227f-4a70-a9e7-fac540112da7`, about
[fava-profile](profile.md). An agent answered that `Draft` is that inheritance and moved the
`tags` and `content` readers onto it (A22).

> what if event builder supports encryption itself? … finalize() // doesnt work because something wants to be encrypted but encrypt() wasnt used … that way List could just use this kind of thing internally too?

> fava.publish wouldn't know about encryption itself, right? it would just try to finalize the event and event builder would bitch about it?

> encrypting inside tags is probably yagni

2026-11-06, Claude Code session `9417d933-227f-4a70-a9e7-fac540112da7`; exact UTC times
unavailable. The orchestrating session put the outline to him (pending content, `finalize`
refusing, `draft.encrypt(&encryptor)`, an encryptor implemented by `Fava` and by a signer); he
answered "ok, go ahead". This changes A22's "no list support lives here". A26.

> group.publish(&fava, event_builder).start() -> instead of an .simple_group(...) in the event builder. It sets the h tag (if it wasnt set), and calls with the appropriate relays function so it publishes to the correct relays

2026-11-09, Claude Code session `2d8c4ab5-3119-4060-b120-6b5022b24451`, transcript location
517; exact UTC message time unavailable. *Adjacent*: `fava-simple-groups` prepares its `h` rows
using the ordinary draft interface and delegates publication. Group-specific draft extensions
and relay hints on `EventBuilder` are superseded ([Protocols](protocols.md) A13–A15).

> "fava-event-builder::Draft" ??? what's that?

> whats the idiomatic rust way of naming something like this? BuildEvent or EventBuild sounds really confusing when something called EventBuilder exists imho

An agent proposed renaming `Draft` (and its `fava::Draft` re-export) to `EventBuilderExt` and
adding inherent forwarding methods on `EventBuilder` so plain `EventBuilder` callers need no extra
trait import, while typed wrappers (`Profile`, `List`, `FollowList`, `ServerList`, and the rest)
inherit all `EventBuilder` methods via `EventBuilderExt`. The user agreed:

> ok, lets go with that cleanest rust fit

2026-12-04, current session; exact UTC message time unavailable. This changes A22 and A24.

An agent presented a plan to restore `EventBuilder::repost`, tighten NIP-22 malformed-parent root
propagation, and expose NIP-10/NIP-22 thread parsing (initially proposed as three types:
`ThreadReference`, `ThreadRoot`, and `ThreadParent`) plus `reply_filter`. The user answered:

> thread parsing is useful; I'm surprise it requires so many different types and duplicated data; I leave it up to you to review if that makes sense or not.
> defensive programming is good: events can carry any kind of crazy payloads so being a bit defensive on what we do and how we parse them is a good thing
> go ahead

2026-12-05 17:38, Antigravity session `bd09f2b9-fa71-49fb-9960-3656d021cba5`. Thread parsing is
simplified to one non-redundant `ThreadTarget` enum returned by `thread_root` and `thread_parent`
(A28); defensive NIP-22 root extraction is tightened in A14; `repost` and `reply_filter` are A27
and A29.

> Fix the missing APIs in fava2 itself, then finish the 29er Next port. Remove NMP entirely so the two libraries don’t need to coexist, and verify the app on iPhone and Mac. Use poteto mode and goal

2027-01-02, Codex session `01a2d6e2-6e67-7f12-a7ef-d962941d5351`. 29er Next needs to compose selected mentions from Swift and accept external tag rows.

## Assumptions

- A1. **Dependency.** `fava-event-builder` depends on `fava-primitives`, which does not depend on
  or re-export `fava-event-builder`. Both JSON input and the DSL populate one draft; finalization
  uses the canonical id operation from `fava-primitives`.
- A2. **Rust API.** `EventBuilder::new() -> Self` starts a draft. `kind(u16)` (`.kind(1)` compiles; a kind is a plain number, [fava-primitives](primitives.md) A21) and
  `content(impl Into<Content>)` set fields (text converts as before; a `Content` built by
  `content!` also adds its rows, A15); `created_at(Timestamp)` sets the time; `id(EventId)`,
  `pubkey(PublicKey)` and `sig(Signature)` set the remaining event fields (A16). Existing
  `tag(Tag)` and `tags(impl IntoIterator<Item = Tag>)` append tags in order. Setters consume and
  return `Self`. `finalize(&self, pubkey: PublicKey) -> Result<Event, BuildError>` borrows the
  draft so failure leaves it editable. `BuildError::MissingKind` identifies the required field.
- A3. **JSON object (constructor renamed 2026-10-28).** `impl TryFrom<serde_json::Value> for
  EventBuilder` with `Error = serde_json::Error`, called as `EventBuilder::try_from(object)`. It
  was an inherent `EventBuilder::from(Value) -> Result`; a `from` that can fail is not the Rust
  idiom, which reserves `from` for the infallible `From` trait, so under the user's "switch
  interfaces to whatever is rust-idiomatic" it became `TryFrom` and the inherent `from` is
  deleted. That frees `EventBuilder::from` for the infallible `From<&Event>` (A19), so the user's
  two `EventBuilder::from(..)` calls map to `try_from` for JSON and `from` for an event. The
  caller supplies an already constructed object, for example with `serde_json::json!`, and owns
  any preceding text parsing. A missing `kind` is accepted in the draft; finalization reports the
  missing required field. `serde_json::from_value` converts the existing field types during
  construction and returns their serde errors. The object is read as a JSON map before its
  fields are converted; `EventBuilder` has no `Deserialize` implementation or JSON text
  constructor.
- A4. **Event result.** Finalization returns the ordinary `fava_primitives::Event`, with
  `sig == None` unless the draft carries a signature (A16). Signing stays a separate operation, as
  previously requested.
- A5. **Draft defaults and JSON fields (changed 2026-10-28).** Empty content and no tags are the
  defaults for both `new()` and omitted JSON fields; every other field stays unset until supplied.
  The recognized JSON fields are the event's seven: `id`, `pubkey`, `created_at`, `kind`, `tags`,
  `content` and `sig`, each converted by its type's serde conversion; `null` leaves a field unset
  and other fields are ignored. Until 2026-10-28 `id`, `pubkey` and `sig` were ignored; the user's
  `EventBuilder::from({ id: 'invalid-id', kind: 1 })` asks for them to be read (A16).
- A6. **Borrowed finalization.** Finalization clones the draft's content and tags. With an
  unset creation time, each invocation chooses the current time anew; an explicit time remains
  fixed. `fava-primitives::compute_id` is the public pure operation called by both construction
  and `Event::compute_id`.
- A7. **Output-only serialization (2026-10-27; seven fields 2026-10-28).** `EventBuilder`
  implements `serde::Serialize` and nothing else of serde. It serializes in `Event`'s field order,
  `{ id, pubkey, created_at, kind, tags, content, sig }`, all always present; an unset field is
  `null`, and tags keep their order. (It was `{ kind, content, tags, created_at }` until the draft
  carried every field; the event's order makes a draft and an event read alike.) It has no
  `Deserialize` and no JSON text constructor: input stays `EventBuilder::try_from` (A3), which
  reads the serialized form back into the same draft. A caller
  that inspects a draft or edits it as JSON uses this serialization instead of a second copy of
  the fields; no setters were added for it.
- A8. **Owner of semantic tagging (2026-10-27; completed 2026-12-05).** The user asked to "add
  support on event builder to tag events and pubkeys" (2026-10-27) and for `EventBuilder::repost`
  (2026-09-04). Event and pubkey tagging, `reply`, `repost` (A27), and thread-reading/filter
  helpers (A28, A29) all live in `fava-event-builder`. This supersedes their placement in
  [publications](publications.md) A22 and closes [boundaries](boundaries.md) A8 (group `h`
  preparation lives in `fava-simple-groups`). The scenarios in
  `crates/fava-event-builder/tests/features/` are the executable specification.
- A9. **Reference identity and verbatim raw rows (2026-10-27).** A row's *reference* is its tag
  name plus its first value, the part NIP-01 indexes
  (`https://raw.githubusercontent.com/nostr-protocol/nips/master/01.md`, nostr-protocol/nips
  `0b54c4d1c70b046fbb2e3c599c09b641e00f5dcd`). Names and values compare exactly, as strings:
  `P` and `p` are different references. Only the semantic helpers skip a row whose reference is
  already in the draft, whichever call added the existing row, and the existing row stays as it
  is: no relay hint, marker or author is merged into it. `tag`, `tags`, `EventBuilder::try_from`
  and `EventBuilder::from(&Event)` append rows verbatim, repeated rows included, so a draft keeps every row the caller wrote
  (the user wants a kind 3 with broken rows written "as-is", [product](product.md), and
  `fava-follows` appends through `tag`). One private helper decides whether a reference is
  present, and later helpers reuse it.
- A10. **`tag_pubkey` (2026-10-27).** `EventBuilder::tag_pubkey(self, pubkey: PublicKey) -> Self`
  appends `["p", "<public key hex>"]`, the NIP-01 `p` shape with no relay hint, unless the draft
  references that key (A9). It cannot fail. After `tag(["p", alice])`, `tag_pubkey(alice)` adds
  nothing; after `tag_pubkey(alice)`, a raw `tag(["p", alice])` is appended, because the caller
  wrote it.
- A11. **`tag_event` (2026-10-27).** `EventBuilder::tag_event(self, event: &Event) -> Self`
  takes the plain `Event` and cannot fail. It appends, in this order, each skipped when the draft
  references it (A9): (1) when the event is replaceable or addressable (`is_replaceable(kind)`,
  `is_addressable(kind)`, so `Event::coordinate()` is `Some`), `["a", "<kind>:<pubkey>:<d>"]`
  with `d` from the event's first `d` tag, empty for kinds 0, 3 and 10000 to 19999; (2)
  `["e", "<event id hex>", "", "<author hex>"]`; (3) `["p", "<author hex>"]`. An ephemeral event
  gets the `e` and `p` rows only: NIP-01 defines `a` for replaceable and addressable events.
  This is the user's "adds e and p tag, if its replaceable also adds a", "3xxxx events should get
  a and e tags" and "events should p-tag the author of the event they are tagging". The `e` row
  is NIP-01's, with the author as the fourth value (NIP-01, NIP-22 and NIP-25 put the author
  there), not NIP-10's five-slot `["e", id, relay, marker, pubkey]` with an empty marker, which
  exists to carry a marker that only a reply has. The builder knows no relay, so the relay hint
  slot is `""` where a later slot is filled and an `a` row carries none. Hints from
  `EventWithRelays` are not read. Each call appends at the end of the draft and the builder
  never sorts rows. NIP-25 pairs `a` with `e` for addressable events
  (`https://raw.githubusercontent.com/nostr-protocol/nips/master/25.md`, same revision as A9).
- A12. **`tag_event` on a kind 1 draft, and on one's own event (2026-10-27).** "Should follow
  nip-10 tagging" is read as NIP-10's rule that authors of tagged events are `p`-tagged. On a
  kind 1 draft the unmarked `e` row reads as a reply to that event to NIP-10 readers (NIP-10:
  "Kind 1 events with `e` tags are replies to other kind 1 events"); the user's words ask for `e`
  and `p`, so `tag_event` writes them. Quoting an event without replying is a different request.
  The draft's author is chosen at `finalize`, so `tag_event` on an event of the same author
  `p`-tags that author as well.
- A13. **`reply` to a kind 1 note, NIP-10 (2026-10-27).** The user wrote
  `EventBuilder::reply(event)`, so `EventBuilder::reply(parent: &Event) -> Self` is a constructor
  that cannot fail. For a kind 1 parent it returns a kind 1 draft with empty content and no
  creation time; every setter still applies, and a later `kind(x)` replaces the kind and keeps
  the tags. Source: NIP-10 at the revision of A9
  (`https://raw.githubusercontent.com/nostr-protocol/nips/master/10.md`), which says that kind 1
  events with `e` tags are replies to kind 1 events (L29), gives the marked form
  `["e", <id>, <relay>, <marker>, <pubkey>]` (L31), a single `root` row for a direct reply to the
  root (L40 to L42), `e` tags sorted from root to direct parent (L15), and the reply's `p` tags
  as the parent's author plus all of the parent's `p` tags (L51). Rows, in order:
  - Root, read from the parent's own `e` rows (the marker is the fourth value). A row counts only
    when its first value parses as an event id (`EventId::from_hex`); every other `e` row, a
    bare `["e"]` included, is skipped before the search, so it never hides a usable row. Among the
    counted rows: the row marked `root`; else the row marked `reply`; else the first row not
    marked `mention` (the deprecated positional scheme, which NIP-10 keeps "to keep backward
    compatibility"; `mention` is a marker NIP-10 once had, removed in nostr-protocol/nips commit
    0023ca8, and a row so marked is not a root); else the parent is the root. The root id is
    written in lowercase hex.
  - A parent that is the root: `["e", "<parent id>", "", "root", "<parent author>"]` alone.
  - Any other parent: `["e", "<root id>", "<root hint>", "root"]` with the root author as a fifth
    value when the root row carries a public key there (the fifth value of a `root` or `reply`
    row; the fourth value of a positional row), then
    `["e", "<parent id>", "", "reply", "<parent author>"]`. A fifth or fourth value that is not a
    public key gives the root no author. The root hint is the parent row's third value as
    written, `""` when absent. The builder knows no relay, so it writes no other hint.
  - `p` rows: the parent's author, the root's author when known, then each `p` row of the parent
    whose value is a public key (`PublicKey::from_hex`; a row whose value is not one is skipped),
    with the key and its third value (the relay hint) when it is not empty, in the parent's order.
    Each key is written in lowercase hex, and each row goes through the reference check of A9, so
    none repeats, `["p", "EE…"]` and `["p", "ee…"]` included: the draft never gets an invalid or
    case-duplicated `p`. The parent event is only read and never changes.

  Agent readings where NIP-10 is silent: a parent row that cannot be read (an `e` row with no
  event id, a `p` value or author slot that is not a public key) is skipped, or leaves the root
  without an author, instead of being copied, and ids and keys are written in lowercase hex,
  because NIP-01 allows only lowercase hex there and a copied row would put an invalid or
  case-duplicated tag in the draft; hints are copied as written; the two-marker form for a reply to a reply is implied by
  L40, not stated; a `reply` row without a `root` row, the positional scheme and a root row
  without a pubkey are read as above because real parents are malformed or old; an unmarked
  row's fourth value is the author when it is a public key (NIP-01 L78 puts the author there and
  `tag_event` writes that shape, A11), anything else there is ignored (the fifth value of a marked row likewise); L23 ("authors of the `e` tags SHOULD be `p` tags") and L51 differ only when the root
  author is not among the parent's `p` rows, and adding both satisfies both. A parent that is not
  kind 1 is A14.
- A14. **`reply` to any other event, NIP-22 (2026-10-27).** The user wrote "support for nip22 when
  the base event is a non-kind-1". For a parent whose kind is not 1, `EventBuilder::reply` returns
  a kind 1111 draft (NIP-10: "Kind 1 replies MUST NOT be used to reply to other kinds, use
  NIP-22"), empty content, no creation time, every setter applying as in A13. Source: NIP-22 at
  the revision of A9 (`https://raw.githubusercontent.com/nostr-protocol/nips/master/22.md`):
  uppercase tags name the root scope and lowercase tags the parent, `K`/`k` are required, `P`/`p`
  carry the authors of nostr events, and "when the parent event is replaceable or addressable,
  also include an `e` tag referencing its id". Rows, in order, each through the reference check of
  A9 (uppercase and lowercase names are different references, so `E` and `e` never collide):
  - Root scope. A parent of kind 1111 passes on its readable `E`, `A`, `I`, `K` and `P` rows in
    the parent's order, defensively enforcing a single root identity family and at most one `K`
    tag (tightened 2026-12-05): the first readable `E`, `A` or `I` locks the root family — an `I`
    locks to external (keeping that one `I` and dropping any subsequent `I`, `A` or `E`), while an
    `A` or `E` locks to Nostr (keeping at most one `A` and at most one `E`, and dropping any
    subsequent duplicate `A`/`E` or conflicting `I`); at most one readable `K` is kept (the first).
    A row is readable when its first value is: `E` an event id (`EventId`), `A` a coordinate
    (`Coordinate`) and `P` a public key (`PublicKey`), each written in canonical form (lowercase
    hex); `I` and `K` any non-empty value as written, because `K` can be an external type such as
    `web` (NIP-73). An `E` row keeps its id and hint and, when its fourth value is a public key
    (`PublicKey::from_hex`), that author in canonical form; nothing after it is kept, as on the
    NIP-10 path. The later values of the other rows stay as written. A row that is not readable is
    skipped. The parent continues a thread only when one of these rows is an `E`, `A` or `I`. The
    copied rows go through the reference check of A9, so a `P` row with the key in uppercase hex
    and one in lowercase become one row, the first. A comment on an external identifier has an `I`
    and no `P`, and none is added. Any other parent is the root: `["A", "<kind>:<pubkey>:<d>"]`
    when it is replaceable or addressable, else `["E", "<id>", "", "<author>"]`; then
    `["K", "<parent kind>"]` and `["P", "<author>"]`.
  - Parent, always the event replied to: `["a", "<kind>:<pubkey>:<d>"]` when it is replaceable or
    addressable, then `["e", "<id>", "", "<author>"]`; then `["k", "<parent kind>"]` and
    `["p", "<author>"]`. The relay slot is `""` for the reason in A11.

  Agent readings where NIP-22 is silent: (1) a replaceable or addressable root is named by `A`
  alone, as in the NIP's article example, without an `E` beside it; (2) the root scope comes
  before the parent group, as in every example; (3) the parent's own lowercase `p` rows are not
  copied, because NIP-22 has no equivalent of the NIP-10 rule that a reply carries the parent's
  `p` tags (only the authors and `q` mentions are `p`-tagged); (4) a kind 1111 parent with no
  readable `E`, `A` or `I` row is an ordinary parent and becomes the root, since it names no
  root to continue; (5) a comment to a kind 1 parent is never produced: NIP-22 does not say, and the user's
  "nip-10 reply for kind:1" rule sends kind 1 to A13; (6) the `e` row is NIP-01's, with the
  author as the fourth value, as in A11.
- A15. **Content mentions (2026-10-27).** The user's request names a variadic method call; Rust
  has no variadic methods. **The macro shape is the user's selection:** offered Rust forms, the
  user chose "Template macro with `{}` placeholders (Recommended)" (quoted under
  [Requested](#requested)), so `content!("hello {}, read {} and {}", alice, &article, &event)?`
  passed to `EventBuilder::content` is the user's choice. History: the orchestrating agent had
  announced that same form as its own pick, as the closest to the requested call and using `{}`,
  the placeholder in the user's 2026-08-19 `.content("hello {}", bob)`
  ([boundaries](boundaries.md)), before the user answered; the user's answer then confirmed it.
  Everything below beyond that shape is agent assumption, not a user choice or quote: the
  `Content` and `Mention` types, the `#[doc(hidden)]` helpers, the `concat!` pass-through, the
  blanket conversion from text, and the exact tag rows.
  - **Surface.** `content!` (exported at the crate root) returns `Result<Content,
    fava_nip19::Error>`. `Content` holds the text and the rows its mentions need; it converts from
    any `Into<String>`, so `EventBuilder::content(impl Into<Content>)` stays the one content
    setter. A mention is `Mention`, built only from a `PublicKey` or an `&Event`. The two
    `#[doc(hidden)]` methods on `Content` exist only because the macro expands in the caller's
    crate. The draft still stores `content: String`; `Serialize` and JSON input (A3) do not
    change for mentions.
  - **Template.** One string literal, `format!` rules: each `{}` takes one mention in order, `{{`
    and `}}` are literal braces, a wrong count is a compile error, and a named capture such as
    `{alice}` is refused (the template passes through `concat!`, so `format_args!` will not
    capture variables from it, RFC 2795). A template that is not a literal does not compile. The
    REPL does not expose mentions: it has no template syntax, and a runtime template would be a
    second form.
  - **Text and rows**, with `nostr:` URIs from NIP-21 and NIP-27 and `q` rows from NIP-18, NIP-10
    and NIP-22, all at the revision of A9, encoded by `fava-nip19` (never here). A `PublicKey` is
    `nostr:nprofile1…` and `["p", <key>]`. A replaceable or addressable event is `nostr:naddr1…`
    (identifier from the first `d` tag, empty for kinds 0, 3 and 10000 to 19999; author; kind),
    `["q", "<kind>:<pubkey>:<d>"]` and `["p", <author>]`. Any other event is `nostr:nevent1…` with
    its id, author and kind, `["q", <id>, "", <author>]` and `["p", <author>]`. No relay hint is
    written, for the reason in A11. NIP-18 says mentions of `nevent`, `note` and `naddr` "must be
    converted into `q` tags"; NIP-10 and NIP-22 say the authors of `q` tags and mentioned pubkeys
    should be `p`-tagged; NIP-27 leaves `p` for a mentioned profile to the client.
  - **Setting.** `EventBuilder::content` replaces the text and adds the rows in argument order
    (the macro's arguments in the order written, not the order of the placeholders in the text:
    with explicit indices, `"{1} then {0}"`, the text names the second argument first and the rows
    still list the first argument first), through the reference check of A9 (the one private
    duplicate-check helper), so a key mentioned twice, or a key that also wrote a mentioned event, gets one `p`, and a row already in
    the draft stays as it is. A second `content` call replaces the text and leaves earlier rows.
  - **Errors.** `fava_nip19::Error` is returned as the codec reports it (for example an `naddr`
    whose `d` value exceeds 255 bytes). There is no fallback to `nevent` and no mention is
    dropped. The draft is untouched because the error comes before `content` runs. In
    `builder.set_content(content!(…)?)` the `?` returns from the caller's function with the builder,
    so a caller that keeps the draft binds the `Content` first.
- A16. **A draft carries every event field (2026-10-28).** The user: "make it possible for event
  builder to set any field, including id, sig, etc". The draft holds `id: Option<EventId>`,
  `pubkey: Option<PublicKey>`, `created_at: Option<Timestamp>`, `kind: Option<u16>`,
  `tags: Vec<Tag>`, `content: String` and `sig: Option<Signature>`, the field types of `Event`.
  They are set from JSON (A5) or by `id(EventId)`, `pubkey(PublicKey)` and `sig(Signature)`,
  named like the existing `kind` and `created_at` setters. No setter clears a field: a script
  that wants a field unset builds the draft without it, as A76 of [E2E apps](e2e-apps.md)
  already does for tags and kind.
- A17. **Finalization fills only unset fields (2026-10-28).** The user: "since id is already set
  we skip it instead of computing the right id". `finalize(&self, pubkey)` keeps every field the
  draft has and fills the unset ones: the author with the `pubkey` argument, the creation time
  with the current time, the id with `compute_id` over the event's fields (the preset author and
  time included), and the signature with `None`. A preset id is not checked against the fields
  and a preset signature is not verified; that is how a script builds an event that fails
  `Event::verify` with `Id` (a preset id) or `Signature` (a preset signature over a computed id);
  a draft with no signature gives `Unsigned`. Only a missing kind fails finalization.
- A18. **A preset author wins over the `finalize` argument (2026-10-28).** When the draft has a
  `pubkey` and `finalize` names another, the draft's is kept, silently. Reasons: the user's rule
  is that a set field is kept (A17), and the same holds for `created_at` since 2026-10-26; the
  user asked that a draft made from an event have its pubkey "null", which only matters if a set
  pubkey survives `finalize`; and a mismatched author is one more way to build a tampered event.
  Rejected: the argument wins (a preset pubkey would then be a field nothing reads, against "set
  any field"), and an error on a mismatch (a check on a path whose purpose is building unchecked
  events). The cost: `finalize(bob)` on a draft with `pubkey` alice makes alice's event, and a
  signer for bob then refuses it ([fava-signer](signer.md) A3).
- A19. **A draft from an event (2026-10-28).** The user: "::from() here would get the event1's
  data, null id, sig, pubkey, and created_at, the rest stays the same". `impl From<&Event> for
  EventBuilder`, called as `EventBuilder::from(&event)`, copies `kind`, `tags` (verbatim, A9) and
  `content` and leaves `id`, `pubkey`, `created_at` and `sig` unset, so `finalize` makes a new
  event for its author at the current time. `impl From<Event> for EventBuilder` is the same
  conversion by value (`Self::from(&event)`), so `signer.sign(event)` and `signer.sign(&event)`
  share one rule ([fava-signer](signer.md) A10); this is an engineering choice that supports that
  call syntax, not a separate user request. `EventWithRelays` is not a source: its `event` is the `Event`.
  The JSON path differs on purpose: `try_from` of an event's JSON keeps all seven fields, so it
  finalizes to that same event (A5), while `from(&event)` derives a new one.
- A20. **An id that is not an event id (2026-10-28).** The user's `'invalid-id'` is read as
  illustrative of "a wrong id that fails verify". `Event::id` is an `EventId`, 32 bytes, and
  `fava-primitives` owns that type, so `"invalid-id"` cannot be an event's id: `try_from` returns
  `EventId`'s serde error for it, and the draft is not made. A wrong id that fails `verify` is any
  64-hex id that is not the hash of the fields, such as all zeros or another event's id. Widening
  `Event::id` to hold arbitrary text would change `fava-primitives`' event type for every
  consumer to serve one test script, and is not done.
- A21. **Signing replaces a preset signature (2026-10-28).** signing sets
  `event.sig` to the signer's signature whatever it was, and `LocalSigner` signs `event.id` as it
  stands and refuses an event of another author ([fava-signer](signer.md)). So a preset
  signature survives only on an event that is not signed afterwards, and a preset wrong id still
  fails with `Id` after signing, because `verify` checks the id first. Nothing in signing changes.
- A22. **The `EventBuilderExt` trait, inherent forwards on `EventBuilder`, reads and removal (updated 2026-12-04).** Every setter of
  A2 and A10–A11 (`kind`, `set_content`, `tag`, `add_tags`, `tag_pubkey`, `tag_event`, `created_at`,
  `id`, `pubkey`, `sig`; the renames are A23), `refuse`, `retain_tags(impl FnMut(&Tag) -> bool)`,
  the readers `tags(&self) -> &[Tag]` and `content(&self) -> &str`, and `encrypt` (A26) live once
  in `pub trait EventBuilderExt: Sized` as provided methods over two `#[doc(hidden)]` required
  methods, `fn event_builder_mut(&mut self) -> &mut EventBuilder` and
  `fn event_builder(&self) -> &EventBuilder`, each setter returning `Self`. `EventBuilder`
  implements `EventBuilderExt` with `self` and also exposes inherent forwarding methods for every
  provided method on `EventBuilderExt`, so plain `EventBuilder` callers need no extra trait import.
  A wrapper such as `fava_nip51::List` or `fava_profile::Profile` implements `EventBuilderExt` by
  handing out its inner builder and inherits every method returning the wrapper; callers import
  `EventBuilderExt` to call those methods on wrapper types or in generic `T: EventBuilderExt` code.
  The rule: every builder method a wrapper should have lives on `EventBuilderExt` (with an inherent
  forward on `EventBuilder`), so a method added to the builder reaches every wrapper at once.
  `event_builder_mut()` and `event_builder()` are `#[doc(hidden)]`: they are for implementing the
  trait, not for ordinary callers. Constructors (`new`, `reply`, `from`, `try_from`) and `finalize`
  stay inherent on `EventBuilder`: a wrapper that publishes converts into an `EventBuilder` (A25).
  (Renamed from `Draft` with `draft()`/`draft_ref()` on 2026-12-04; no compatibility alias.)
- A23. **Readers take the plain names (2026-11-02, the user's "option B").** A reader and a
  setter of the same name would each win or lose depending on whether the receiver is owned or
  borrowed, so the setters give way. The appending `tags(iter)` becomes `add_tags(iter)`, the
  user's choice. The content setter becomes `set_content(impl Into<Content>)`, the agent's choice
  by the same rule: it replaces the content, so `set_`, where `add_tags` appends. `tag(tag)`
  keeps its name: no reader collides with it.
- A24. **`EventBuilderExt` comes with `fava` (2026-11-02; renamed 2026-12-04).** Plain
  `EventBuilder` callers need no extra trait import (A22); callers using builder methods on a
  wrapper type import `fava_event_builder::EventBuilderExt`, and `fava` re-exports it as
  `fava::EventBuilderExt` ([fava](fava.md) A28).
- A25. **`Publishable` lives here (2026-11-05, agent decision; updated 2026-12-04 for `EventBuilderExt`).** The publish input,
  `enum Publishable { Builder(EventBuilder), Event(Arc<Event>) }`, converts from any
  `T: EventBuilderExt + Into<EventBuilder>`, from `Event` and from `Arc<Event>`. It is defined in this crate
  because the compiler accepts that blanket conversion beside the two event conversions only
  where `EventBuilder` and `EventBuilderExt` are local. The `EventBuilderExt` bound excludes `&Event`, which A19
  turns into a new draft. Publishing owns what it means ([fava-publications](publications.md)
  A43); this crate only names the two inputs.
- A26. **Pending encryption (2026-11-06, the user's outline).** `Encrypted::to_self(text)` and
  `Encrypted::to(peer, text)` are content values: `set_content` takes them (`From<Encrypted> for
  Content`; `Content` carries the value beside its text and tags). The draft keeps the value apart
  from its content string, which is empty meanwhile, so `content()` reads `""` and the serialized
  draft shows `""`, never the plaintext. `finalize` refuses with `BuildError::Unencrypted` while a
  value is pending, after the missing-kind check. `EventBuilderExt::encrypt(self, &E) -> impl Future<Output =
  Result<Self, E::Error>> + Send` (and the inherent forward `EventBuilder::encrypt`) asks the encryptor once for the pending value, sets the
  ciphertext as the content and sets the author to the key the encryptor encrypted from, replacing
  a preset one: the content is readable by that key and the peer only, so a publish as another
  session fails with that session's signer mismatch instead of publishing content its author
  cannot read ([fava-nip51](nip51.md) A6 had the same rule). A draft with nothing pending is
  returned untouched and the encryptor is not asked. It takes the draft by value, as every setter
  does; a refusal drops the draft. A later `set_content` of text replaces a pending value. There
  is one pending value, the content: no tag value is encrypted (the user's "probably yagni").
  `Encryptor: Sync` has `type Error` and one method,
  `encrypt(&self, peer: Option<PublicKey>, plaintext: &str) -> impl Future<Output =
  Result<(PublicKey, String), Self::Error>> + Send`: `None` is the encryptor's own key, and it
  returns the key it encrypted from with the NIP-44 ciphertext. Returning the key, rather than a
  separate `public_key()`, resolves `to_self` and the author from one answer and keeps the method
  names apart from `Signer::public_key`. `Arc<E>` forwards. `fava` implements it for `Fava` (its
  logged-in signer) and `fava-signer` for `dyn Signer` ([fava-signer](signer.md) A15); the orphan
  rule allows no impl for every `S: Signer`, so a signer is passed as `Arc<dyn Signer>`. Agent
  design, reviewed by Opus.
- A27. **`repost` (2026-12-05).** `EventBuilder::repost(target: &Event) -> Self` is an infallible
  constructor matching `reply` (A13) and `tag_event` (A11), with no wrapper target type or error
  type. It selects `KIND_REPOST` (`6`, `fava-primitives`) for a kind `1` text note and
  `KIND_GENERIC_REPOST` (`16`) for every other kind; tags `target` via `tag_event(target)`
  (emitting a valid 2-cell `a` tag for any replaceable or addressable target via
  `target.coordinate()`, a 4-cell `e` tag with an empty relay hint and target author, and `p` for
  `target`'s author only — anti-threading: never copying thread tags, `"root"`/`"reply"` markers,
  or other `p` tags from `target`); appends `["k", "<target.kind>"]` when `target.kind != 1`; and
  sets `content` to `serde_json::to_string(target)` when `target.sig.is_some()` and `target` has
  no NIP-70 protected tag (`tag.kind() == "-"`), leaving `content` empty `""` otherwise. Projected
  through UniFFI as `#[uniffi::constructor(name = "repost")]`. Empty relay hints follow A11 (still
  an open owner call).
- A28. **Thread parsing: `ThreadTarget`, `thread_root`, and `thread_parent` (2026-12-05).**
  Following the user's review rejecting redundant structs and duplicated fields, thread parsing
  exposes one enum `ThreadTarget` (`Event { id, kind: Option<u16>, author, hint }`,
  `Coordinate { coordinate, id, hint }`, `External { id, kind: Option<String>, hint }`) with
  convenience accessors (`author()`, `hint()`, `event_id()`, `coordinate()`) and two pure
  functions: `thread_root(&Event) -> Option<ThreadTarget>` and
  `thread_parent(&Event) -> Option<ThreadTarget>`. `Coordinate` carries its own `kind` and
  `public_key` without duplicating them; `External` carries no Nostr `author`; `Event.kind` is
  `Option<u16>` (`Some(KIND_TEXT_NOTE)` for NIP-10, parsed `u16` from the first readable `K`/`k`
  for NIP-22, `None` if absent or non-numeric). Both functions share the exact NIP-10 and
  single-family NIP-22 parsing logic used by `EventBuilder::reply` (A13, A14) and return `None`
  for non-reply kinds or events without readable thread tags.
- A29. **`reply_filter` and `From<FilterSnapshot> for fava::Filter` (2026-12-05).**
  `pub fn reply_filter(target: &Event) -> FilterSnapshot` selects the reply filter from `target`
  so apps never duplicate NIP-10 vs NIP-22 filter selection: kind `1` -> `kinds: [1], #e: [id]`;
  replaceable or addressable (`target.coordinate().is_some()`) -> `kinds: [1111], #A: [coordinate]`;
  kind `1111` -> `kinds: [1111], #e: [id]`; any other kind -> `kinds: [1111], #E: [id]`.
  `fava-event-builder` keeps zero dependency on `fava`; `fava` implements
  `From<FilterSnapshot> for Filter` (preserving empty `Some(BTreeSet::new())` non-matching sets),
  keeping `fava`'s `subscribe`/`query` signatures on `impl Into<Vec<Filter>>` ([fava](fava.md) A30)
  with no extra filter types (Rust's orphan rule E0117 prohibits `From<FilterSnapshot> for
  Vec<Filter>`). Callers pass `Filter::from(reply_filter(&target))` to `fava.subscribe(...)` or
  `fava.query(...)` and can chain `.limit(...)`/`.since(...)` on the returned live `Filter`.

- A30. **Runtime mention fragments (2027-01-02).** `Content::from_parts` composes ordered
  literal text and typed public-key mentions. Each mention writes a `nostr:npub…` URI and
  contributes `p` through the same setter and deduplication used by `content!`. Swift exposes
  the combined operation as `setContentParts`. The Swift `addTags` boundary parses external
  tag rows through `fava-primitives` and appends the batch only if all rows are nonempty.

## Design

`fava-event-builder` owns event drafts, their DSL and JSON input, semantic tagging (`tag_pubkey`,
`tag_event`, `reply`, `repost`), NIP-10/NIP-22 thread parsing (`ThreadTarget`, `thread_root`,
`thread_parent`, `reply_filter`), and finalization. `fava-primitives` owns `Event`, its field
types, kind constants (`KIND_REPOST`, `KIND_GENERIC_REPOST`, `KIND_COMMENT`, …), `FilterSnapshot`,
and the canonical id calculation. Protocol construction composes the DSL; signing receives the
resulting event through its separate owner.

A draft can be incomplete and can carry any event field. Callers start empty, from a JSON object
(`try_from`), from an existing event (`from(&Event)`, which keeps kind, tags and content), or from
a reply or repost (`reply(&Event)`, `repost(&Event)`), and edit through the same chained methods.
Finalization requires `kind` and keeps every field the draft has; it fills an unset author from
its argument, an unset creation time with the current time, and an unset id with the id operation
from `fava-primitives` (A16 to A19). Failure identifies the missing `kind` and leaves the draft
available to complete and finalize again.

Semantic helpers such as `tag_pubkey`, `tag_event`, `reply` and `repost` skip a row the draft
already references; raw `tag`, `add_tags`, `try_from` and `from(&Event)` keep every row as written
(A9 to A14, A27). `EventBuilder::reply`, `thread_root`, and `thread_parent` share one defensive
NIP-10/NIP-22 tag parser (A13, A14, A28), and `reply_filter` builds the matching `FilterSnapshot`
which converts into `fava::Filter` via `Filter::from(reply_filter(&target))` (A29).

The setters and readers are written once, in the `EventBuilderExt` trait, so a type that wraps a
builder, such as a list or profile, inherits all of them by handing out its builder (A22).
`EventBuilder` forwards all of them as inherent methods so plain `EventBuilder` callers need no
extra trait import.

Content can wait to be encrypted (A26). Publishing knows nothing of encryption: it finalizes, and
the builder refuses.

```rust
let draft = EventBuilder::new().kind(4).tag_pubkey(bob).set_content(Encrypted::to(bob, "hi"));
fava.publish(draft.clone()).start(); // Err(PublishError::Build(BuildError::Unencrypted))
fava.publish(draft.encrypt(&fava).await?).start()?; // NIP-44 from the logged-in key to bob
```

`EventBuilder` is exported only by `fava-event-builder`; `fava-primitives` has no builder module
or re-export. Apps and protocol construction import the DSL from its owning crate.

A draft can be shown: its `Serialize` output is the event's seven fields, unset ones `null` (A7).
Showing a draft and rebuilding it through `EventBuilder::try_from` are the whole of the crate's
JSON surface.
