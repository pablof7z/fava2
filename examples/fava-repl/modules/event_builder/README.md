# event_builder

A Nostr client turns what its user types into events, and checks the events it receives. Here
Alice, Bob and Carol share one client: Alice posts a note, Bob replies, Carol joins the thread,
Alice publishes an article that Bob comments on and shares, and the client catches a note someone
altered. The client writes the words; `fava-event-builder` writes every tag. Nothing is
published here: [`publication_progress`](../publication_progress/) sends events to relays.

The lines are [`fava-repl`](../../README.md)'s language, and each method is in
[`fava-event-builder`'s README](../../../../crates/fava-event-builder/README.md). Each section
below is one of `scripts/`, which you can replay:

```sh
tools/cargow run -p fava-repl < examples/fava-repl/modules/event_builder/scripts/reply.txt
```

## Three people, one client

Every script starts by giving each person a key and a scope that signs as them (Carol's lines,
where she appears, are the same):

```text
use fava::Scope
use fava_signer_local::LocalSigner
use fava_event_builder::EventBuilder

$alice_signer = LocalSigner::generate()
$alice = $alice_signer.public_key()
$bob_signer = LocalSigner::generate()
$bob = $bob_signer.public_key()
$as_alice = $fava.scoped(Scope::new().with_signer($alice_signer))
$as_bob = $fava.scoped(Scope::new().with_signer($bob_signer))
```

Signing in and switching accounts are [`account`](../account/)'s story.

## Post a note

Alice writes a note, tags it `#nostr` so it shows up under that hashtag, and tags Bob so his client
tells him:

```text
$draft = EventBuilder::new().kind(1).content("Trying fava2 this weekend with Bob #nostr").tag(["t", "nostr"]).tag_pubkey($bob)
$note = $as_alice.sign($draft)
# {"content":"Trying fava2 this weekend with Bob #nostr","created_at":1793214221,"id":"32d7…","kind":1,
#  "pubkey":"c00f…","sig":"7987…","tags":[["t","nostr"],["p","639b…"]]}
$note.verify()
# null
```

Signing fills in the author, the time, the id and the signature. `scripts/objects.txt` also signs
a note of Bob's in the same session.

A mention inside the text (`nostr:nprofile1…`) is written in Rust with `fava-event-builder`'s
`content!`, which also adds the tag; the REPL has no Rust macros:

```rust
let post = EventBuilder::new()
    .kind(1)
    .content(content!("Trying fava2 this weekend with {}", bob)?)
    .finalize(alice)?;
```

## Reply in a thread

Alice asks who is coming and tags Carol. Bob replies, and Carol answers Bob. The client only
writes the words: `EventBuilder::reply` picks the kind and the NIP-10 rows that put each reply
under the right post and notify everyone in the thread.

```text
$note = $as_alice.sign(EventBuilder::new().kind(1).content("Who's coming to the meetup on Friday?").tag_pubkey($carol))
$reply = $as_bob.sign(EventBuilder::reply($note).content("I'll be there"))
$reply.tags
# [["e","<note>","","root","<alice>"],["p","<alice>"],["p","<carol>"]]
$answer = $as_carol.sign(EventBuilder::reply($reply).content("Me too, see you both"))
$answer.tags
# [["e","<note>","","root","<alice>"],["e","<reply>","","reply","<bob>"],
#  ["p","<bob>"],["p","<alice>"],["p","<carol>"]]
```

`scripts/reply.txt`.

## Comment on an article

The same call under an article gives a NIP-22 comment, kind 1111: the article is the root
(uppercase rows) and the parent (lowercase rows). A reply to the comment keeps the article as
the root and makes Bob's comment the parent.

```text
$article = $as_alice.sign(EventBuilder::new().kind(30023).content("Relays are servers, and that is fine.").tag(["d", "relays-are-servers"]).tag(["title", "Relays are servers"]))
$comment = $as_bob.sign(EventBuilder::reply($article).content("Great read, bookmarked"))
$comment.tags
# [["A","30023:<alice>:relays-are-servers"],["K","30023"],["P","<alice>"],
#  ["a","30023:<alice>:relays-are-servers"],["e","<article>","","<alice>"],["k","30023"],["p","<alice>"]]
$answer = $as_carol.sign(EventBuilder::reply($comment).content("Same, the part on outbox routing especially"))
$answer.tags
# [["A","30023:<alice>:relays-are-servers"],["K","30023"],["P","<alice>"],
#  ["e","<comment>","","<bob>"],["k","1111"],["p","<bob>"]]
```

`scripts/comment.txt`.

## Share an article and a note

Bob points his followers at two of Alice's posts. `tag_event` writes the rows for each: an `a`
row for the article's address, an `e` row with the author, and Alice's `p` row once. Tagging the
same event or person again adds nothing.

```text
$share = EventBuilder::new().kind(1).content("Two good reads from Alice").tag_event($article).tag_event($note)
$share.tags
# [["a","30023:<alice>:relays-are-servers"],["e","<article>","","<alice>"],["p","<alice>"],["e","<note>","","<alice>"]]
$again = $share.tag_event($article).tag_pubkey($alice)
assert_eq!($again.tags.count, 4)
$shared = $as_bob.sign($share)
```

`scripts/tagging.txt`, which also keeps a `p` row written by hand.

## Pick up a saved draft

The composer saved what Alice had typed as JSON. Restoring it gives a draft back, and it is not
an event until it has a kind:

```text
$draft = EventBuilder::try_from({
  "content": "Notes from the meetup",
  "created_at": 10000,
  "tags": [["t", "meetup"]]
})
$e = $draft.finalize($alice)
assert_eq!($e.message, "MissingKind")
$draft = $draft.kind(1).content("Notes from the meetup, part 1")
```

`scripts/drafts.txt` goes on to run the language on that draft.

## Catch an altered note

A client verifies what it receives. Someone takes Alice's note, changes the text, and keeps her
id and signature; another puts Bob's signature on it. Both fail, each with its reason:

```text
$note = $as_alice.sign(EventBuilder::new().kind(1).content("Meetup on Friday at 7").tags([["t", "nostr"]]).created_at(10000))
$edited = EventBuilder::from($note).content("Meetup is cancelled").created_at($note.created_at).id($note.id).sig($note.sig).finalize($alice)
$v = $edited.verify()
assert_eq!($v.message, "Id")
$copy = EventBuilder::from($note).created_at($note.created_at)
$other = $as_bob.sign(EventBuilder::new().kind(1))
$forged = $copy.sig($other.sig).finalize($alice)
$v = $forged.verify()
assert_eq!($v.message, "Signature")
```

`.id`, `.sig` and `.pubkey` are how a test builds what a forger would send; signing never repairs
them. `scripts/tampering.txt` adds the unsigned event and a wrong id, and its test checks each
event with `Event::verify` from outside the REPL.
