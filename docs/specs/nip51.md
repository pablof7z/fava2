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

## Assumptions

- A1. **Owner and dependencies.** `fava-nip51` depends on `fava-primitives`, `fava-event-builder`,
  `fava-signer` and `serde_json`, and on no owner and not on `fava`: it builds and finalizes
  drafts and reads events, and never queries, signs or publishes. It names no kind and no tag name.
- A2. **`List`.** `List` holds an `EventBuilder` and the encrypted edits not yet applied.
  `List::new()` starts an empty list, as `EventBuilder::new()` starts an empty draft, and the
  kind is set with the `kind` setter (the user's `fava_nip51::new().kind(12345)`): one way to set
  a kind. The first list when none exists is "just an empty event" with the additions.
  `List::from(&event)` (and from an owned `Event`) starts from an existing list through
  `EventBuilder::from`, so author, creation time, id and signature are unset. `List` implements
  `Draft` ([fava-event-builder](event-builder.md) A22), so every event-builder setter works on it
  and returns the `List`. On a list, `set_content` sets the raw encrypted section: what it writes must
  be the encrypted payload `finalize` can decrypt (A5). It adds `add_item(tag, encrypted: bool)`,
  `remove_item(tag, encrypted: bool)` and `finalize` (A6). The user's `list.reset()` (2026-08-12)
  is not built: `List::new()` is the empty list.
- A3. **One matching rule.** An item matches a tag when the values of one start with all the
  values of the other: `["p", alice]` and `["p", alice, "wss://hint"]` match each other. A row that
  is only a tag name, such as a stray `["p"]`, is not an item of that name and matches only an
  identical tag: otherwise it would block an add and go with a removal of every row of its name.
  `add_item` appends the tag at the end of its section unless an item in that section matches it,
  so adding twice adds once. `remove_item` removes every item of its section that matches. Each
  call touches only the section `encrypted` names. Every other row, tags that are not items such as
  a set's `d` and rows nothing can read, keeps its place. A public edit is applied to the builder at
  once, through the builder's `tags()`, `tag` and `retain_tags`; the encrypted section is read
  through `content()` ([fava-event-builder](event-builder.md) A22–A23).
- A4. **A public edit does not read the content.** With `encrypted: false` the content is kept
  byte for byte, whatever it holds, and no encryption is used. `remove_item` takes the flag for
  this reason: removing from both sections would read the content on every removal.
- A5. **The encrypted section.** The content holds the encrypted items as the NIP-51 JSON array of
  tags, encrypted to the author's own public key. It is read as NIP-04 when it contains `?iv=`,
  NIP-04's separator (NIP-51 says to look for "iv"; NIP-44's base64 never has `?`), and as NIP-44
  otherwise; empty content has no encrypted items. It is always written with NIP-44, so an old
  NIP-04 list becomes NIP-44 the first time an encrypted item is added or removed. A public-only
  save leaves it NIP-04: the 2026-08-13 words say a public edit does not read the content, which
  narrows "when the user .save()s it" (2026-08-12). An array entry that is not an array of strings
  is skipped when read and kept when written. When no encrypted item is left, the content becomes
  empty.
- A6. **`finalize`.** `List::finalize(&self, signer: Option<&Arc<dyn Signer>>)` is async and
  returns `Result<Event, fava_nip51::Error>`; `Scoped::signer()` is passed as it comes. The author
  is the signer's public key (a preset `pubkey` wins, as in `EventBuilder::finalize`). With
  encrypted edits it decrypts the content when there is any, applies the edits in call order,
  encrypts the result and sets it as the content; then it finalizes the builder. With none it uses
  the signer only for its key. A missing signer or encryption part is refused before anything is
  asked of the signer (signer A12). It borrows the list, so a refusal leaves it editable. The
  event is unsigned: `Scoped::publish` signs it.
- A7. **One door to finish.** `List` has no `Into<EventBuilder>`, so it is not offered to
  `Signer::sign` or `Scoped::sign`: the conversion would drop encrypted edits not yet applied.
  The hidden `Draft::draft()` accessor could still be cloned and signed; nothing guards against
  that.
  `List::finalize` then `Scoped::publish` is the way a list is published. An app that wants it
  signed first passes the finalized event to `Scoped::sign`.
- A8. **Which version is edited.** The caller passes the list to start from, normally the version
  its scope knows best (`Scoped::query` for the kind and author; the cache keeps the newest).
  Nothing rebases the edit onto a newer version found later; merging concurrent edits is out of
  scope ([fava-publications](publications.md) A24).
- A9. **Reading.** The public items are `event.tags`. `fava_nip51::private_items(&event, signer)`
  is async and returns the encrypted items as `Vec<Tag>` under A5, an empty vector for empty
  content.
- A10. **`fava_nip51::Error`.** `NoSigner` (no signer to finalize with or to read encrypted items),
  `NoEncryption` (the signer lacks NIP-44, or NIP-04 for an old list's content),
  `Signer(SignerError)` (the signer refused or the text does not decrypt), `Content` (the
  decrypted text is not a JSON array) and `Build(BuildError)` (the draft cannot be finalized). It is
  the crate's own error, as `fava_nip19::Error` is; there is no error per list kind.
- A11. **Typed lists.** A list concept's crate wraps `fava_nip51::List` in its own type: a
  constructor that sets its kind, `From<&Event>`, `Draft` through one accessor to the inner
  list's builder, its domain edits written as `add_item` and `remove_item` calls, and a
  `finalize` that forwards. It adds no error of its own and reads with `private_items`. It takes
  the `encrypted` choice from the caller and passes it on.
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
- A13. **Local first.** An edit with encrypted items cannot become an event until the signer has
  decrypted and encrypted, so with an offline remote signer the app sees it only once the signer
  answers. Public edits show at once, as any publication does.

## Design

`fava-nip51` gives every kind the same list semantics; a list concept's crate adds the meaning of
its rows. A list is an event draft with two sections: public items are tags, edited at once;
encrypted items live in the content and are applied in `finalize`, the one async step, which needs
the author's signer for NIP-04 or NIP-44 (signer A11–A14). Through `Draft` a list takes every
event-builder setter, so it is used like an `EventBuilder` up to `finalize`.

```rust
use std::sync::Arc;
use fava::Draft; // fava_event_builder::Draft, re-exported
use fava_nip51::List;
use fava::Filter;
use fava_primitives::Tag;

// A list of any kind, public items only: the signer gives only the author.
let event = List::new()
    .kind(12345)
    .add_item(Tag::public_key(alice), false)
    .finalize(scope.signer())
    .await?;
scope.publish(event)?;

// Edit the best-known simple-groups list, adding an encrypted group. (How fava-simple-groups
// hands the app this filter is its own design; the app spells no 10009 once it exists.)
let me = scope.account().expect("a signed-in scope");
let current = scope.query(Filter::new().kinds(10009).authors(me));
let list = match current.first() {
    Some(event) => fava_simple_groups::List::from(event.as_ref()),
    None => fava_simple_groups::List::new(),
};
let event = list
    .add_group(&group, true)   // decrypted, edited and re-encrypted with NIP-44 in finalize
    .add_relay(&relay, false)  // a tag now; the content is not read for it
    .created_at(now)           // any event-builder setter, through Draft
    .finalize(scope.signer())
    .await?;
scope.publish(event)?;

// Read a list: public items, then the decrypted ones.
if let Some(event) = scope.query(Filter::new().kinds(12345).authors(me)).first() {
    let private = fava_nip51::private_items(event, scope.signer()).await?;
    for item in event.tags.iter().chain(&private) {
        println!("{:?}", item.as_slice());
    }
}
```

A typed list is a thin wrapper. Simple groups' kind 10009, as a sketch of how `fava-simple-groups`
fits; its NIP-29 design is in [Protocols](protocols.md#fava-simple-groups):

```rust
// In fava-simple-groups.
pub struct List(fava_nip51::List);

impl Draft for List {
    fn draft(&mut self) -> &mut EventBuilder {
        self.0.draft()
    }

    fn draft_ref(&self) -> &EventBuilder {
        self.0.draft_ref()
    }
}

impl List {
    pub fn new() -> Self {
        Self(fava_nip51::List::new().kind(10009))
    }

    /// One `["group", id, relay]` row per host of the group.
    pub fn add_group(self, group: &SimpleGroup, encrypted: bool) -> Self {
        Self(group.relays().iter().fold(self.0, |list, relay| {
            list.add_item(Tag::custom("group", [group.id(), relay.as_str()]), encrypted)
        }))
    }

    pub fn add_relay(self, relay: &RelayUrl, encrypted: bool) -> Self {
        Self(self.0.add_item(Tag::custom("r", [relay.as_str()]), encrypted))
    }

    // remove_group and remove_relay are the same calls with remove_item.

    pub async fn finalize(
        &self,
        signer: Option<&Arc<dyn Signer>>,
    ) -> Result<Event, fava_nip51::Error> {
        self.0.finalize(signer).await
    }
}

impl From<&Event> for List {
    fn from(event: &Event) -> Self {
        Self(event.into())
    }
}
```

A mutes crate is the same shape: `mute_pubkey(pubkey, encrypted)` is
`add_item(Tag::public_key(pubkey), encrypted)` on its own kind.

### Built on the event builder

Rust has no inheritance, so `List` cannot extend `EventBuilder` and call `super`. It gets the same
effect from the `Draft` trait: every setter is written once in `fava-event-builder` as a provided
method over the one accessor `draft(&mut self) -> &mut EventBuilder`, so `EventBuilder`, `List`
and every typed list share the same setters, each returning its own type. `List::finalize` is the
"own finalize": it applies the encrypted edits and then calls `EventBuilder::finalize`. List
support stays out of `EventBuilder`: `fava-signer` depends on `fava-event-builder`, so the builder
cannot use a signer's encryption, and every event would get an async finalize it does not need.
