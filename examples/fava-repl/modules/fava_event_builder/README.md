# fava_event_builder

REPL binding of [`fava-event-builder`](../../../../crates/fava-event-builder/README.md):
`EventBuilder`, the draft an app turns into an event. The REPL prints a draft as its seven fields
(`id`, `pubkey`, `created_at`, `kind`, `tags`, `content`, `sig`; unset ones `null`) and clones a
draft on each by-value method, so `$d.kind(1)` shows the new draft and leaves `$d` as it was.
Nothing here is published; [`fava_publications`](../fava_publications/) sends events to relays.

The app writes the words; the builder writes every tag. Scripts that use it:
[`event-builder-objects`](../../showcase/event-builder-objects/),
[`event-builder-reply`](../../showcase/event-builder-reply/),
[`event-builder-comment`](../../showcase/event-builder-comment/),
[`event-builder-tagging`](../../showcase/event-builder-tagging/),
[`event-builder-drafts`](../../showcase/event-builder-drafts/),
[`event-builder-tampering`](../../showcase/event-builder-tampering/).

Each script gives Alice, Bob and Carol a `LocalSigner` first
([`fava_signer_local`](../fava_signer_local/)):

```text
$alice_signer = LocalSigner::generate()
$alice = $alice_signer.public_key()
$bob_signer = LocalSigner::generate()
$bob = $bob_signer.public_key()
```

## Post a note

A note with a hashtag and a mention. Signing fills in the author, the time, the id and the
signature.

```text
$draft = EventBuilder::new().kind(1).set_content("Trying fava2 this weekend with Bob #nostr").tag(["t", "nostr"]).tag_pubkey($bob)
$note = $alice_signer.sign($draft)
$note.verify()
```

```rust,ignore
let event = EventBuilder::new()
    .kind(1)
    .set_content("hello world")
    .tag(Tag::hashtag("nostr"))
    .tag_pubkey(bob)
    .finalize(author)?;      // or fava.sign(draft).await? as the logged-in session
```

A mention inside the text (`nostr:nprofile1…`) is written with `content!`, which also adds the tag.
The REPL has no Rust macros, so only Rust writes it:

```rust,ignore
let post = EventBuilder::new()
    .kind(1)
    .set_content(content!("Trying fava2 this weekend with {}", bob)?)
    .finalize(alice)?;
```

## Reply in a thread

`EventBuilder::reply(&parent)` picks the kind and the NIP-10 rows that put the reply under the right
post and notify everyone in the thread.

```text
$note = $alice_signer.sign(EventBuilder::new().kind(1).set_content("Who's coming to the meetup on Friday?").tag_pubkey($carol))
$reply = $bob_signer.sign(EventBuilder::reply($note).set_content("I'll be there"))
$reply.tags
# [["e","<note>","","root","<alice>"],["p","<alice>"],["p","<carol>"]]
```

```rust,ignore
let root = EventBuilder::new().kind(1).set_content("hello").finalize(alice)?;
let first = EventBuilder::reply(&root).set_content("hi alice").finalize(bob)?;
// ["e", root.id, "", "root", alice], ["p", alice]
let second = EventBuilder::reply(&first).set_content("hi both").finalize(carol)?;
// ["e", root.id, "", "root", alice], ["e", first.id, "", "reply", bob], ["p", bob], ["p", alice]
```

## Comment on an article

The same call under any kind but 1 gives a NIP-22 comment, kind 1111: the article is the root
(uppercase rows) and the parent (lowercase rows). A reply to the comment keeps the article as root.

```text
$article = $alice_signer.sign(EventBuilder::new().kind(30023).set_content("Relays are servers, and that is fine.").tag(["d", "relays-are-servers"]))
$comment = $bob_signer.sign(EventBuilder::reply($article).set_content("Great read, bookmarked"))
$comment.tags
# [["A","30023:<alice>:relays-are-servers"],["K","30023"],["P","<alice>"],
#  ["a","30023:<alice>:relays-are-servers"],["e","<article>","","<alice>"],["k","30023"],["p","<alice>"]]
```

```rust,ignore
let comment = EventBuilder::reply(&article).set_content("nice").finalize(bob)?;
assert_eq!(comment.kind, 1111);
```

## Share an article and a note

`tag_event` writes the rows for an event: an `a` row for an addressable event's address, an `e` row
with the author, and the author's `p` row. A row the draft already has is skipped.

```text
$share = EventBuilder::new().kind(1).set_content("Two good reads from Alice").tag_event($article).tag_event($note)
$again = $share.tag_event($article).tag_pubkey($alice)
assert_eq!($again.tags.count, 4)
```

```rust,ignore
let reaction = EventBuilder::new()
    .kind(7)
    .set_content("+")
    .tag_event(&article)     // a, e and alice's p
    .tag_event(&article)     // nothing new
    .finalize(bob)?;
assert_eq!(reaction.tags.len(), 3);
```

## Pick up a saved draft

A composer saves what the user typed as JSON. `EventBuilder::try_from` restores the draft, and it
is not an event until it has a kind.

```text
$draft = EventBuilder::try_from({ "content": "Notes from the meetup", "created_at": 10000, "tags": [["t", "meetup"]] })
$e = $draft.finalize($alice)
assert_eq!($e.message, "MissingKind")
$draft = $draft.kind(1).set_content("Notes from the meetup, part 1")
```

```rust,ignore
let draft = EventBuilder::try_from(serde_json::json!({
    "content": "Notes from the meetup", "created_at": 10000, "tags": [["t", "meetup"]],
}))?;
```

## Catch an altered note

A client verifies what it receives. `id`, `pubkey` and `sig` set the fields `finalize` would
otherwise fill, and `finalize` keeps them as they are, so a draft can be the event a forger would
send. Each fails `verify()` with its own reason.

```text
$edited = EventBuilder::from($note).set_content("Meetup is cancelled").created_at($note.created_at).id($note.id).sig($note.sig).finalize($alice)
$v = $edited.verify()
assert_eq!($v.message, "Id")
```

```rust,ignore
let unsigned = EventBuilder::new().kind(1).finalize(author)?;
assert_eq!(unsigned.verify(), Err(VerifyError::Unsigned));
let forged = EventBuilder::new().kind(1).sig(Signature::from_byte_array([7; 64])).finalize(author)?;
assert_eq!(forged.verify(), Err(VerifyError::Signature));
```
