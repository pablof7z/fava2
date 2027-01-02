# fava-event-builder

Assemble a Nostr event in Rust from chained calls, from a JSON object or from an existing event,
then finalize it for an author. `finalize` fills in whatever the draft leaves unset among the
author's public key, the creation time and the event id, and returns an unsigned `Event` unless the
draft carries a signature. Drafts can be edited between finalizations and shown as JSON.

## Build an event

```rust,ignore
let event = EventBuilder::new()
    .kind(1000)
    .set_content("hello world")
    .tag(Tag::hashtag("nostr"))
    .finalize(author)?;

println!("{} by {}", event.id, event.pubkey);
```

`new()` starts with empty content and no tags. `kind` takes a number.
`set_content` sets the content from text or from a `content!` value ([below](#mention-keys-and-events-in-content)), `tag` appends one tag, `add_tags` appends several in order,
`retain_tags(|tag| …)` removes the tags it rejects, and `created_at(Timestamp)` sets an explicit
creation time. All return the builder for chaining. `tags()` and `content()` read the draft.

`EventBuilder` provides all of these methods inherently, so plain `EventBuilder` calls need no
extra trait import. The same methods live in the `EventBuilderExt` trait (`fava_event_builder::EventBuilderExt`,
re-exported as `fava::EventBuilderExt`): a type that wraps an `EventBuilder` (such as `Profile`,
`List`, or `FollowList`) implements `EventBuilderExt` by handing out its inner builder and inherits
every method, each returning the wrapper. Import `EventBuilderExt` when calling builder methods on
a wrapper type.

`finalize(&self, author)` borrows the draft and returns `Result<Event, BuildError>`. The event
carries the given author, the explicit `created_at` or else the current time, and the id of the
completed fields. An unset creation time is chosen afresh on each call; an explicit one stays fixed.

## Set the id, author or signature

`id(EventId)`, `pubkey(PublicKey)` and `sig(Signature)` set the remaining event fields. `finalize`
keeps every field the draft has and fills only the unset ones: a preset id, author and signature
reach the event as set.
This is how to build an event that fails `Event::verify`:

```rust,ignore
let wrong_id = EventBuilder::new()
    .kind(1)
    .id(EventId::from_byte_array([0; 32]))
    .finalize(author)?;
assert_eq!(wrong_id.verify(), Err(VerifyError::Id));

let unsigned = EventBuilder::new().kind(1).finalize(author)?;
assert_eq!(unsigned.verify(), Err(VerifyError::Unsigned));

let forged = EventBuilder::new()
    .kind(1)
    .sig(Signature::from_byte_array([7; 64]))
    .finalize(author)?;
assert_eq!(forged.verify(), Err(VerifyError::Signature));
```

An id is 32 bytes: a value that is not 64 hex digits, such as `"invalid-id"` in JSON, is an
error when the draft is made.

## Start from an event

`EventBuilder::from(&event)` starts a draft with the event's kind, tags and content; its id,
author, creation time and signature are unset, so `finalize` makes a new event for the given
author at the current time. `EventBuilder::from(event)` does the same for an owned `Event`.

```rust,ignore
let original = EventBuilder::new().kind(1).set_content("hello").finalize(alice)?;
let copy = EventBuilder::from(&original)
    .tag(Tag::hashtag("new-tag"))
    .finalize(bob)?;
assert_eq!(copy.content, "hello");
assert_eq!(copy.pubkey, bob);
```

The tags are copied as written, like `tag` and `add_tags`.

## Tag a public key

`tag_pubkey(pubkey)` appends `["p", "<public key hex>"]` unless the draft already has a tag with
the name `p` and that key as its first value, whichever call added it. The existing tag stays as
it is, so a `p` tag keeps its relay hint.

```rust,ignore
let event = EventBuilder::new()
    .kind(1)
    .tag(Tag::public_key(alice))
    .tag_pubkey(alice) // already tagged, nothing is added
    .finalize(alice)?;
assert_eq!(event.tags.len(), 1);
```

`tag`, `add_tags`, `EventBuilder::try_from` and `EventBuilder::from` append the rows they are given as
written, repeated rows included: a caller that writes a tag twice gets it twice.

## Tag an event

`tag_event(&event)` appends, in this order, `["a", "<kind>:<pubkey>:<d>"]` when the event is
replaceable or addressable, `["e", "<event id>", "", "<author hex>"]` and `["p", "<author hex>"]`.
The empty third value is the relay hint slot. An ephemeral event gets
the `e` and `p` tags only. A row is skipped when the draft already has a tag with the same name and
first value, so tagging the same event twice, or an event whose author is already tagged, adds only
what is missing and leaves the existing rows as they are.

```rust,ignore
let article = EventBuilder::new()
    .kind(30023)
    .tag(Tag::identifier("my-article"))
    .finalize(alice)?;
let reaction = EventBuilder::new()
    .kind(7)
    .set_content("+")
    .tag_event(&article) // a, e and alice's p
    .tag_event(&article) // nothing new
    .finalize(bob)?;
assert_eq!(reaction.tags.len(), 3);
```

On a kind 1 draft, the unmarked `e` tag reads as a reply to that event to NIP-10 readers. To reply
to a note, use `reply`.

## Reply to a note

`EventBuilder::reply(&parent)` starts a kind 1 draft with the NIP-10 tags for a reply to a kind 1
`parent` (any other kind: [below](#reply-to-any-other-event)). Content and creation time stay unset, so set the content and finalize as usual.

```rust,ignore
let root = EventBuilder::new().kind(1).set_content("hello").finalize(alice)?;
let first = EventBuilder::reply(&root).set_content("hi alice").finalize(bob)?;
// ["e", root.id, "", "root", alice], ["p", alice]
let second = EventBuilder::reply(&first).set_content("hi both").finalize(carol)?;
// ["e", root.id, "", "root", alice], ["e", first.id, "", "reply", bob],
// ["p", bob], ["p", alice]
assert_eq!(second.tags.len(), 4);
```

A reply to a thread's root has the one row `["e", <root id>, "", "root", <root author>]`. A reply to
any other note has the root row, then `["e", <parent id>, "", "reply", <parent author>]`. The
root is read from the parent's `e` tags that start with an event id: the row marked `root`, else the
row marked `reply`, else the first row not marked `mention` (the deprecated positional scheme), else
the parent is the root. A row without a readable id is skipped. A
root row that the parent wrote keeps its relay hint, and keeps its author when it has one: the fifth
value of a marked row, or the fourth value of an unmarked row, when it is a public key. The `p` tags
are the parent's author, the root's author when known, and every `p` tag of the parent whose value
is a public key, with its relay hint, each once. Ids and public keys are written in lowercase hex.
`reply` appends through the same duplicate check as `tag_pubkey`.

Setting `kind` afterwards replaces the kind and keeps the tags.

## Reply to any other event

For a parent that is not kind 1, `reply` starts a kind 1111 NIP-22 comment: NIP-10 forbids a kind 1
reply to another kind. The uppercase tags name the root scope and the lowercase tags name the
parent.

```rust,ignore
let article = EventBuilder::new()
    .kind(30023)
    .tag(Tag::identifier("my-article"))
    .finalize(alice)?;
let comment = EventBuilder::reply(&article).set_content("nice").finalize(bob)?;
// ["A", "30023:<alice>:my-article"], ["K", "30023"], ["P", alice],
// ["a", "30023:<alice>:my-article"], ["e", article.id, "", alice], ["k", "30023"], ["p", alice]
assert_eq!(comment.kind, 1111);
assert_eq!(comment.tags.len(), 7);
let answer = EventBuilder::reply(&comment).set_content("agreed").finalize(carol)?;
// ["A", ...], ["K", "30023"], ["P", alice] as the comment wrote them,
// then ["e", comment.id, "", bob], ["k", "1111"], ["p", bob]
assert_eq!(answer.tags.len(), 6);
```

A parent that is the root has `["A", "<kind>:<pubkey>:<d>"]` when it is replaceable or addressable,
else `["E", "<id>", "", "<author>"]`, then `["K", "<kind>"]` and `["P", "<author>"]`. The parent
group is `["a", ...]` (replaceable or addressable only), `["e", "<id>", "", "<author>"]`,
`["k", "<kind>"]` and `["p", "<author>"]`. When the parent is a kind 1111 comment with a readable
`E`, `A` or `I` tag, its readable root-scope tags are copied in its order, keeping one root
identity family (the first readable `I`, or at most one `A` and at most one `E` — first readable
family wins), at most one readable `K`, and deduplicated `P` tags. `E` needs an event id, `A` a
coordinate and `P` a public key, and they are written in canonical form; `I` and `K` need a
non-empty value (`K` can be an external type such as `web`); an `E` tag keeps its id and hint and,
when its fourth value is a public key, that author in canonical form; the later values of the
other tags are kept as written; a tag that cannot be read is skipped. A comment with no readable
root tag is an ordinary parent and becomes the root.

## Repost an event

`EventBuilder::repost(&target)` builds a NIP-18 repost draft: kind 6 (`KIND_REPOST`) for a kind 1
text note, or kind 16 (`KIND_GENERIC_REPOST`) for any other kind.

```rust,ignore
let repost = EventBuilder::repost(&note).finalize(bob)?;
// kind 6, tags: ["e", note.id, "", alice], ["p", alice], content: JSON of note

let generic = EventBuilder::repost(&article).finalize(bob)?;
// kind 16, tags: ["a", "30023:<alice>:my-article"], ["e", article.id, "", alice],
//                ["p", alice], ["k", "30023"], content: JSON of article
```

- Tags `target` via `tag_event` (adding `a` for replaceable or addressable targets, 4-cell `e`, and
  `p` for `target`'s author only — never copying thread tags or other `p` tags from `target`), plus
  `["k", "<target.kind>"]` when `target` is not kind 1.
- Sets `content` to the serialized JSON of `target` when `target` is signed and has no NIP-70
  protected tag (`["-"]`); leaves `content` empty `""` for unsigned or protected targets.
- Returns an ordinary `EventBuilder`, so setters such as `set_content("")` or `created_at(...)`
  still apply.

## Read a thread and query replies

`thread_root(&event)` and `thread_parent(&event)` return `Option<ThreadTarget>` using the same
NIP-10 (`kind: 1`) and NIP-22 (`kind: 1111`) rules as `EventBuilder::reply`, and return `None` for
non-reply events or events without readable thread tags:

```rust,ignore
use fava_event_builder::{ThreadTarget, reply_filter, thread_parent, thread_root};

if let Some(root) = thread_root(&event) {
    match root {
        ThreadTarget::Event { id, kind, author, hint } => { /* NIP-10 note or NIP-22 E */ }
        ThreadTarget::Coordinate { coordinate, id, hint } => { /* NIP-22 A (+ optional E) */ }
        ThreadTarget::External { id, kind, hint } => { /* NIP-22 I (NIP-73) */ }
    }
}
if let Some(parent) = thread_parent(&event) {
    let _author = parent.author();
    let _event_id = parent.event_id();
}

// Subscribe or query replies to any event without branching on NIP-10 vs NIP-22:
let replies = fava.subscribe(Filter::from(reply_filter(&target))).start()?;
```

`reply_filter(&target)` returns a `FilterSnapshot` (`kinds: [1], #e` for kind 1; `kinds: [1111], #A`
for replaceable/addressable targets; `kinds: [1111], #e` for kind 1111 comments; `kinds: [1111], #E`
for other kinds), which converts into `fava::Filter` via `Filter::from(...)`.

## Mention keys and events in content

`content!` takes a template literal with a `{}` for each mention and returns
`Result<Content, fava_nip19::Error>`. `set_content` takes the `Content` and sets the text
with every mention written as a `nostr:` URI, then adds the tags the mentions need, each unless the
draft already has a tag with the same name and first value:

| Mention | In the text | Tags added |
| --- | --- | --- |
| a `PublicKey` | `nostr:nprofile1…` | `["p", <key>]` |
| an `&Event` that is replaceable or addressable | `nostr:naddr1…` | `["q", "<kind>:<pubkey>:<d>"]`, `["p", <author>]` |
| any other `&Event` | `nostr:nevent1…` with id, author and kind | `["q", <id>, "", <author>]`, `["p", <author>]` |

```rust,ignore
let post = EventBuilder::new()
    .kind(1)
    .set_content(content!("hello {}, read {} and {}", alice, &article, &event)?)
    .finalize(bob)?;
assert!(post.content.starts_with("hello nostr:nprofile1"));
// ["p", alice], ["q", "30023:<bob>:intro"], ["p", bob], ["q", event.id, "", carol], ["p", carol]
assert_eq!(post.tags.len(), 5);
```

A `{}` takes a `PublicKey` or an `&Event`; the template is a string literal, and `{{` and `}}` are
literal braces. Tags follow the order of the arguments, not of the placeholders in the text: with
explicit indices, `"{1} then {0}"`, the text names the second argument first and the tags list the
first argument first. Placeholders are positional: `{}` or `{0}`.

Encoding can fail: an addressable event whose `d` value is over 255 bytes cannot be written as an
`naddr`, and `content!` returns the `fava_nip19::Error`. The `?`
in `builder.set_content(content!(…)?)` returns from the caller's function and takes the draft with
it; bind the result first, `let content = content!(…)?;`, to keep the draft.

When a composer builds content at runtime, `Content::from_parts` accepts literal text and typed
public-key mentions in order. A mention writes a `nostr:npub…` reference and adds its `p` tag
through the same content setter. In Swift:

```swift
let draft = try EventBuilder().kind(9).setContentParts([.text("Hello "), .mention(alice)])
```

Swift clients that receive tag rows at an external boundary can call `try draft.addTags(rows)`. It
keeps nonempty rows in order and fails on an empty row without changing the draft.

## Encrypt the content

Set plaintext as an `Encrypted` value and call `encrypt` with an encryptor before finalizing:

```rust,ignore
let note = EventBuilder::new().kind(30078).set_content(Encrypted::to_self(settings));
assert_eq!(note.finalize(me), Err(BuildError::Unencrypted));
let note = note.encrypt(&fava).await?; // NIP-44 to the logged-in key
fava.publish(note).start()?;

let dm = EventBuilder::new().kind(4).tag_pubkey(bob).set_content(Encrypted::to(bob, "hi"));
let dm = dm.encrypt(&signer).await?; // an Arc<dyn Signer>; NIP-44 from its key to bob
```

- `finalize`, and so publishing, fails with `BuildError::Unencrypted` while a value waits.
  `content()` reads `""` meanwhile and the shown draft never holds the plaintext.
- `encrypt` sets the ciphertext as the content and the encrypting key as the author, replacing a
  preset one. A draft with nothing to encrypt comes back as it is.
- An encryptor implements `Encryptor`: one `encrypt(peer, plaintext)` that returns the key it
  encrypted from and the ciphertext, `peer` `None` meaning its own key. `fava::Fava` and
  `Arc<dyn Signer>` implement it.
- Only the content is encrypted; tag values are not.

## Start from a JSON object

`EventBuilder::try_from` takes a `serde_json::Value` object, such as one built with `json!` or
parsed from text the user wrote, and returns a draft that accepts the same edits.

```rust,ignore
let draft = EventBuilder::try_from(serde_json::json!({
    "kind": 1,
    "content": "hello world",
    "tags": [["t", "nostr"]]
}))?
.set_content("edited");

let event = draft.finalize(author)?;
assert_eq!(event.content, "edited");
```

- Recognized fields are the event's: `id`, `pubkey`, `created_at`, `kind`, `tags`, `content` and
  `sig`; a field of the wrong type is an error. A field that is omitted or `null` stays unset, with
  `content` and `tags` empty; other fields are ignored. Set fields are kept by `finalize`
  ([above](#set-the-id-author-or-signature)), so an event's own JSON finalizes to that same event,
  signature included. To derive a new event from one, use `EventBuilder::from(&event)`.
- A draft may lack `kind`. `finalize` then fails with `BuildError::MissingKind`; the draft stays
  available, so set the kind and finalize again.

## Show a draft

A draft implements `serde::Serialize` in the event's field order,
`{ id, pubkey, created_at, kind, tags, content, sig }`. Every field appears, an unset one as `null`.
Passing that value to `EventBuilder::try_from` rebuilds the same draft, so a draft can be shown as
JSON, edited, and loaded back.

```rust,ignore
let shown = serde_json::to_value(EventBuilder::new().set_content("hello world"))?;
// { "id": null, "pubkey": null, "created_at": null, "kind": null, "tags": [],
//   "content": "hello world", "sig": null }
let draft = EventBuilder::try_from(shown)?;
```

## Swift

With the `uniffi` feature `EventBuilder` is a Swift object (`kind`, `setContent`, `tagPubkey`,
`tagEvent`, `createdAt`, `reply`, `repost`; each setter returns a changed copy) and `Publishable` is the
Swift enum `.builder(EventBuilder)` or `.event(Event)`. See
[Swift bindings](../../docs/specs/swift-bindings.md).
