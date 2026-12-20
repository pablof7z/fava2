# fava-nip51

The list primitive: public items in an event's tags, encrypted items in its content, and the edits
and reads both need, for an event of any kind. `fava-nip51` owns no kind. Each list concept
(simple groups' kind 10009, mutes, bookmarks) keeps its own crate, which spells its kind and its
rows and builds its list on this one ([Protocols](protocols.md)).

## Requested

> … so there's a few primitives that compose into reading/editing a 10009 event, which obviously shouldn't live in nip29 crate, nip29 crate should just be able to very easily construct them in whatever API it exposes.
> …
> 2. many 1xxxx events allow for using encrypted payloads, for example, keep my list of muted people in the encrypted content) and, importantly, mixing them  (i.e. I might have some encrypted muted people and some public muted people). Perhaps the API semantic should be list.reset() (wipe it), list.add(item, encrypted=false), list.remove(item), list.save()
> …
> * existing events can be encrypted using nip04 or nip44 -- I believe both are supported; we should default to supporting both and upgrading any event we find into nip44 (i.e. if we find an old event that has nip04 encryption, when the user .save()s it it uses nip44 encryption).
> * encrypting event payloads is, on its own, a recurring primitive that goes beyond "lists" and should be a reusable primitive (i.e. nip-60 and nip-61 also uses it outside the context of lists).
> …
> I'm using "save()" as stand-in, I don't know if that should be publish() or something else; all of this is just pseudocode, use your own judgement, don't overfit to my pseudocode.

2026-08-12 09:35, Codex session `019ff524-d366-7402-9195-71d530f8ebb8`, of NMP. The full message,
with the rebasing it asked for and the later change to that, is in
[Protocols](protocols.md#follows-and-list-edits).

> ok, this is exactly why I asked you for the nip51 examples. ALL of those are WRONG. NONE of those belong in nip51. NIP-51, as it stands, is a dumping ground of completely unrealted concepts (mute list, followsets, bookmarks, pinned events) and all they have in common is that the semantics are the same.
>
> ALL those examples should be independent crates, whenever we want to support them, that provide that functionality like nmp-bookmarks, nmp-followset, nmp-mutes, etc, etc

2026-08-12 10:20, Codex session `019ff524-d366-7402-9195-71d530f8ebb8`. Still holds: the concepts
are separate crates; what they share, "the semantics", is this crate.

> … This is a made up thing, if editing an event that has encrypted content and the app says "add this encrypted tag to it" and the signer has no encryption support fucking obviously we can reject immediately, if the app says "add this tag unecrypted" we dont fucking need to read whats in the content; we just add the fucking tag and that's it …

2026-08-13 16:16, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`.

> … just an empty event (i.e. in the case of a .follow() it's just a new "add [ "p", .... ]" on top of an empty set) -- obviously that's encoded by the nip02 crate (i.e. each crate decides what "theres no event yet, add "follow \<pubkey>" to that" …

2026-08-14 07:02, Codex session `019ffd16-bba9-78e0-a3b3-3cca78affd60`.

> "Kind 10009 belongs to NIP-51, not this crate"
>
>
> NO! bullshit! there MUST NOT BE A NIP-51 CRATE

2026-08-24 13:43, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`, rejecting an agent's move of
kind 10009 out of the simple-groups crate. Changed by the 2026-11-02 request below: there is a
`fava-nip51` crate, and kind 10009 stays with simple groups.

> the replaceable updates thing is something that is ok to design now so we have the flexibility to make that happen at some point; but it's not something we need to support out of the gate -- we can just construct the event change on top of the best-known version at the time of publishing and hope for the best

2026-09-04 14:48, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. A list edit starts from the
best-known version and is not rebased later (A8).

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

2026-11-02 11:56, Claude Code session `7d04c8c2-9847-46b1-ab8c-cb7172c43e75`. The API is
illustrative. This changes the 2026-08-24 statement above. *Adjacent*
([fava-event-builder](event-builder.md), [Protocols](protocols.md)): lists are built on the event
builder, and typed list crates build on this one.

An agent's first design kept a list beside the event builder: `List::into_builder(signer)` returned
an `EventBuilder`, because `EventBuilder` gave "no way to read or remove its tags". The user
answered:

> "give no way to read or remove its tags." .... just fucking add them to event builder, ffs
>
> couldn't List inherit/extend EventBuilder, something like having its own finalize that does the relevant encryption if needed and then calls `super()` or something like that?
>
> the other option would be to simply have all this list support thing in the event builder itself

2026-11-02 12:22, Claude Code session `7d04c8c2-9847-46b1-ab8c-cb7172c43e75`. The agent then
proposed: tag and content reads and tag removal on `EventBuilder`; one trait in
`fava-event-builder` that holds every setter once, which `EventBuilder` and any wrapper implement
through one accessor; `fava_nip51::List` holding an `EventBuilder` and its pending encrypted edits,
with `add_item(tag, encrypted)`, `remove_item(tag, encrypted)` (the flag kept) and its own async
`finalize` that encrypts when needed and then finalizes the builder, and no `into_builder`; typed
lists wrapping `List` the same way; and list support kept out of `EventBuilder` itself, since
`fava-signer` depends on `fava-event-builder` and every event would get an async finalize. The
user answered "I agree with all this" (12:26, same session). *Adjacent*
([fava-event-builder](event-builder.md)): the reads, the removal and the trait are that crate's.

Once `fava.publish` took an event builder ([fava-publications](publications.md) A43), a list was
still finished with `List::finalize(signer)`, because it had no conversion into an `EventBuilder`.
The user asked:

> fava.publish(mute_list) sounds like a good idea to me; any reason why its not?

> perhaps for things that need encrypting we require using list.encrypt()? so like list.finalize() could check "do I need to encrypt anything?" so that only of if the encrypted part was modified of the event then we need to call upon list.encrypt()

> yeah, the other option would be something like a chain like list.add_private_item(tag).remove_private_item(tag).... and that it must finish with .encrypt(signer) — I don't have a preference for either one; choose whatever makes most sense

2026-11-06, relayed by the orchestrating Claude Code session; exact session and UTC time
unavailable. The chain was chosen then, and replaced the same day (below). *Adjacent*
([fava-publications](publications.md)): the offline rule there, "I should be able to publish
something while offline and see it as an unsigned event because my signer is not available right
now", holds for public edits (A13).

> adding/removing shouldn't decrypt anything; the list that comes in from() should be assumed to have the decrypted content right away; … it shouldn't be up to high level order components like List to own decrypting their underlying payload

> once a payload has been decrypted, have the possibility of decrypting it once, store the decrypted payload

> what if event builder supports encryption itself? … finalize() // doesnt work because something wants to be encrypted but encrypt() wasnt used … that way List could just use this kind of thing internally too?

2026-11-06, Claude Code session `9417d933-227f-4a70-a9e7-fac540112da7`; exact UTC times
unavailable. The rest of the exchange, about the encryption store and publishing, is in
[fava](fava.md#requested) and [fava-event-builder](event-builder.md#requested). The orchestrating
session's outline: `List::from(&Decrypted)` holds the decrypted private items; private edits are
data edits that set the content as `Encrypted::to_self(rows)`; an unedited private section keeps
its ciphertext; `PendingList`, `List::encrypt(signer)`, the async `private_items`, this crate's
crypto and its `fava-signer` dependency go. He answered "ok, go ahead". This supersedes the chain
(`PendingList`) chosen from the entry above.

## Assumptions

- A1. **Owner and dependencies.** `fava-nip51` depends on `fava-primitives`, `fava-event-builder`
  and `serde_json`, and on no owner, not on `fava-signer` and not on `fava`: it edits drafts and
  reads decrypted events, and never decrypts, encrypts, queries, signs or publishes. It names no
  kind and no tag name.
- A2. **`List`.** `List` holds an `EventBuilder` and the encrypted section's rows when they are
  known. `List::new()` starts an empty list, as `EventBuilder::new()` starts an empty draft, and
  the kind is set with the `kind` setter (the user's `fava_nip51::new().kind(12345)`): one way to
  set a kind. The first list when none exists is "just an empty event" with the additions.
  `List::from(&decrypted)` starts from a `fava_primitives::Decrypted` (what `fava.decrypt`
  returns): the event through `EventBuilder::from`, so author, creation time, id and signature are
  unset, and the plaintext's rows as the encrypted items. `List::from(&event)` (and from an owned
  `Event`) starts from an event that was not decrypted, for public edits; its encrypted items are
  known only when the content is empty. `List` implements `EventBuilderExt`
  ([fava-event-builder](event-builder.md) A22), so every event-builder setter, `encrypt`
  included, works on it and returns the `List`. On a list (or any typed wrapper built on it),
  `set_content` replaces the raw content: nonempty or pending-encryption content makes the private
  items unknown so a later private edit is refused instead of restaging stale rows, while empty
  content makes the private items known-empty. It adds `add_item(tag)`, `remove_item(tag)`,
  `add_item_matching(tag, pred)`, and `remove_items_matching(pred)` for public items, and
  `add_private_item(tag)`, `remove_private_item(tag)`, `add_private_item_matching(tag, pred)`,
  and `remove_private_items_matching(pred)` for encrypted ones
  (A6), and converts into an `EventBuilder` (A7). The user's `list.reset()` (2026-08-12) is not
  built: `List::new()` is the empty list.
- A3. **One matching rule and predicate helpers.** Default tag matching applies one rule in both
  sections:
  - A tag of length `<= 1`, such as a stray `["p"]` or `["group"]`, is not an item of that name
    and matches only an identical tag, so it neither blocks an add nor goes with a removal.
  - A single-letter NIP-01 tag (`tag.single_letter_tag().is_some()`, length `>= 2`) compares tag
    name and primary value (`[..2]`), ignoring differing optional hints in cells `2+`:
    `["p", alice]`, `["p", alice, "wss://a"]`, and `["p", alice, "wss://b"]` all match each other
    (and identically for `e`, `a`, `t`, `r`, etc.).
  - A multi-letter tag (length `>= 2`) uses one-way prefix matching (`item.starts_with(tag)`), so
    a longer row carrying trailing metadata (such as `["group", "pizza", "wss://a", "Name"]`)
    matches `["group", "pizza", "wss://a"]`, while a malformed shorter row (`["group", "pizza"]`)
    neither blocks adding a valid row nor is silently deleted when removing one.
  - Typed list crates that need domain-specific equivalence (such as canonical `RelayUrl` equality
    across trailing slashes or mixed-case hosts) use `add_item_matching`, `remove_items_matching`,
    `add_private_item_matching`, and `remove_private_items_matching`, which apply a caller-supplied
    predicate to decoded tags while keeping `fava-nip51` kind-blind and tag-name-blind and keeping
    the `UNKNOWN_PRIVATE_ITEMS` refusal contract on undecrypted private sections.
  An add appends the tag at the end of its section unless an item in that section matches it,
  so adding twice adds once. A removal removes every item of its section that matches. Each
  call touches only its own section: `add_item` and `remove_item` (and their `_matching` variants)
  the public one, `add_private_item` and `remove_private_item` (and their `_matching` variants)
  the encrypted one. Every other row, tags that are not items such as
  a set's `d` and rows nothing can read, keeps its place. A public edit is applied to the builder at
  once, through the builder's `tags()`, `tag` and `retain_tags`; the encrypted section is read
  through `content()` ([fava-event-builder](event-builder.md) A22–A23).
- A4. **A public edit does not read the content.** `add_item` and `remove_item` keep the content
  byte for byte, whatever it holds, and use no encryption. The removals are split for this reason
  too: removing from both sections would read the content on every removal.
- A5. **The encrypted section.** The content holds the encrypted items as the NIP-51 JSON array of
  tags, encrypted to the author's own public key. Reading either NIP is `fava.decrypt`'s, through
  `fava-signer` ([fava-signer](signer.md) A14: `?iv=` is NIP-04, NIP-51's "iv"); empty content has
  no encrypted items. It is always written with NIP-44 (`EventBuilderExt::encrypt`), so an old NIP-04 list
  becomes NIP-44 the first time an encrypted item is added or removed. A public-only save leaves
  it NIP-04: the 2026-08-13 words say a public edit does not read the content, which narrows "when
  the user .save()s it" (2026-08-12). An array entry that is not an array of strings is skipped
  when read and kept when written. When no encrypted item is left, the content becomes empty.
  Plaintext that is not a JSON array leaves the encrypted items unknown, as for an undecrypted
  event.
- A6. **Private edits are data edits (2026-11-06, the user's outline).** `add_private_item(tag)`
  and `remove_private_item(tag)` return the `List`. Each edits the known rows in call order and
  sets them as the content to encrypt, `Encrypted::to_self(rows)`, or empty content when none is
  left ([fava-event-builder](event-builder.md) A26). Nothing is decrypted: the rows came with
  `List::from(&decrypted)`. The list then finalizes only after `list.encrypt(&fava)` or
  `list.encrypt(&signer)`, which writes NIP-44 and makes the encrypting key the author, so
  publishing it as another session fails instead of publishing content its author cannot read.
  A list whose private section was not edited keeps its content byte for byte and needs no
  `encrypt`. `PendingList`, `PendingList::encrypt(signer)` and `fava_nip51::Error` are deleted:
  the run-time check the user first proposed ("list.finalize() could check do I need to encrypt
  anything") is now the builder's, generic for every draft.
- A6a. **A private edit on unknown items is refused (decided under the ruling quoted above).** On a
  `List::from(&event)` whose content is not empty, the encrypted items are unknown
  (`private_items()` is `None`). A public edit adds or removes its tag and leaves the content
  untouched. A private edit refuses: the list calls `EventBuilder::refuse`, `finalize` (and so `publish`)
  fails with `BuildError::Refused`, and no private item is dropped. The edit chain stays
  synchronous and `encrypt` is not asked. `EventBuilder::refuse` (and `EventBuilderExt::refuse`) and `BuildError::Refused` are the
  builder's generic refusal state, not nip51 vocabulary. Edit private items from
  `List::from(&fava.decrypt(&event).await?)`.
- A7. **One door to publish.** `List` converts into an `EventBuilder` (`From<List> for
  EventBuilder`, its content as it is), so `fava.publish(list)` and `fava.sign(list)` take it like
  `Profile` or `FollowList`, and publishing finalizes it as the session (publications A43). A list
  with content still to encrypt fails there with `PublishError::Build(BuildError::Unencrypted)`.
  `List::finalize(signer)` and the `encrypted: bool` parameter are deleted.
- A8. **Which version is edited.** The caller passes the list to start from, normally the version
  its scope knows best (`Scoped::query` for the kind and author; the cache keeps the newest).
  Nothing rebases the edit onto a newer version found later; merging concurrent edits is out of
  scope ([fava-publications](publications.md) A24).
- A9. **Reading.** The public items are `event.tags`. `List::private_items()` is synchronous and
  returns the encrypted items as `Option<Vec<Tag>>` under A5: `None` when they are unknown, so it
  never reports "no private items" when it does not know. The async
  `fava_nip51::private_items(&event, signer)` is deleted.
- A10. **No error of its own.** `fava_nip51::Error` is deleted with the crate's crypto. A list with
  no kind, or content still to encrypt, fails at publish with `PublishError::Build`; decrypting
  fails in `fava.decrypt` with `fava_signer::EncryptionError`.
- A11. **Typed lists.** A list concept's crate wraps `fava_nip51::List` in its own type: a
  constructor that sets its kind, `From<&Event>` and `From<&Decrypted>`, `EventBuilderExt` through one
  accessor to the inner list's builder, its domain edits written as item calls (private ones
  included: one type, each edit written once), and `From<its list> for EventBuilder` that
  forwards. It adds no error of its own and reads with `private_items`.
- A12. **`fava-follows`. Done (2026-11-02).** `FollowList` is the typed kind-3 list of A11:
  `follow(key)` and `unfollow(key)` are `add_item` and `remove_item` of the public
  `Tag::public_key(key)`, and the old free `follow` and `unfollow` are deleted. The app first
  finished with the async `finalize(scope.signer())`, though kind 3 never encrypts; since
  2026-11-05 `FollowList` has no `finalize` and converts into an `EventBuilder`, which
  `fava.publish(list)` finalizes ([fava-publications](publications.md) A43), so it is one door
  again. Matching is A3's, on
  text: the old edits compared parsed keys, which differed only for an uppercase hex `p` row (not
  valid in NIP-01). `fava-follows` now reads only lowercase hex, so a followed key is always one
  the edits can name ([Protocols](protocols.md) A5a). Moving it showed that A3 as first written
  let a stray `["p"]` row block every follow and go with every unfollow; a row that is only a tag
  name now matches only an identical tag (A3).
- A13. **Local first.** A `List` with only public edits publishes like any draft, so offline it
  shows at once as an unsigned event. An edit with encrypted items cannot become an event until
  the signer has decrypted and encrypted, so with an offline remote signer the app sees it only
  once `encrypt` returns. With an encryption store, decrypting a list read before needs no signer
  ([fava](fava.md) A50, A51).

## Design

`fava-nip51` gives every kind the same list semantics; a list concept's crate adds the meaning of
its rows. A list is an event draft with two sections: public items are tags; encrypted items live
in the content, read from the decrypted event the list starts from. Every edit is a data edit.
Decrypting is `fava.decrypt`'s and encrypting is the builder's `encrypt`, the one async step
([fava-event-builder](event-builder.md) A26). Through `EventBuilderExt` a list takes every event-builder
setter, and a `List` converts into an `EventBuilder`, so it is published like one.

```rust
use fava::EventBuilderExt; // fava_event_builder::EventBuilderExt, re-exported
use fava_nip51::List;
use fava::Filter;
use fava_primitives::Tag;

// A list of any kind, public items only: publish finalizes it as the session, offline too.
let list = List::new().kind(12345).add_item(Tag::public_key(alice));
fava.publish(list).start()?;

// Edit the best-known simple-groups list, adding an encrypted relay. (How fava-simple-groups
// hands the app this filter is its own design; the app spells no 10009 once it exists.)
let current = fava.query(Filter::new().kinds(10009).authors(me)).get();
let list = match current.first() {
    Some(event) => fava_simple_groups::List::from(&fava.decrypt(event).await?),
    None => fava_simple_groups::List::new(),
};
let list = list
    .add_group(&group)          // a tag
    .add_private_relay(&relay)  // the encrypted rows, set as content to encrypt
    .created_at(now)            // any event-builder setter, through EventBuilderExt
    .encrypt(&fava)             // NIP-44 to the logged-in key, recorded in the encryption store
    .await?;
fava.publish(list).start()?;

// Read a list: public items, then the decrypted ones.
if let Some(event) = fava.query(Filter::new().kinds(12345).authors(me)).get().first() {
    let private = List::from(&fava.decrypt(event).await?).private_items().unwrap_or_default();
    for item in event.tags.iter().chain(&private) {
        println!("{:?}", item.as_slice());
    }
}
```

A typed list is a thin wrapper. Simple groups' kind 10009, as a sketch of how `fava-simple-groups`
could fit (A11); its NIP-29 design is in [Protocols](protocols.md#fava-simple-groups):

```rust
// In fava-simple-groups.
pub struct List(fava_nip51::List);

impl EventBuilderExt for List {
    fn event_builder_mut(&mut self) -> &mut EventBuilder {
        self.0.event_builder_mut()
    }

    fn event_builder(&self) -> &EventBuilder {
        self.0.event_builder()
    }
}

impl List {
    pub fn new() -> Self {
        Self(fava_nip51::List::new().kind(10009))
    }

    /// One `["group", id, relay]` row per host of the group.
    pub fn add_group(self, group: &SimpleGroup) -> Self {
        Self(group.relays().iter().fold(self.0, |list, relay| {
            list.add_item(Tag::custom("group", [group.id(), relay.as_str()]))
        }))
    }

    /// An `["r", relay]` row in the encrypted section.
    pub fn add_private_relay(self, relay: &RelayUrl) -> Self {
        Self(self.0.add_private_item(Tag::custom("r", [relay.as_str()])))
    }
}

impl From<List> for EventBuilder {
    fn from(list: List) -> Self {
        Self::from(list.0)
    }
}

impl From<&Decrypted> for List {
    fn from(decrypted: &Decrypted) -> Self {
        Self(decrypted.into())
    }
}

impl From<&Event> for List {
    fn from(event: &Event) -> Self {
        Self(event.into())
    }
}
```

A mutes crate is the same shape: `mute_pubkey(pubkey)` is
`add_item(Tag::public_key(pubkey))` and `mute_pubkey_privately(pubkey)` is
`add_private_item(Tag::public_key(pubkey))` on its own kind.

### Built on the event builder

Rust has no inheritance, so `List` cannot extend `EventBuilder` and call `super`. It gets the same
effect from the `EventBuilderExt` trait: every setter is written once in `fava-event-builder` as a provided
method over the accessors `event_builder_mut(&mut self) -> &mut EventBuilder` and `event_builder(&self) -> &EventBuilder`, so `EventBuilder`, `List`
and every typed list share the same setters, each returning its own type. The "own finalize" the
user pictured is the builder's own pending encryption, which every draft has: the builder knows
only the `Encryptor` trait it defines, which `fava` and `fava-signer` implement, so it needs no
signer, and a draft with nothing to encrypt never awaits anything.
