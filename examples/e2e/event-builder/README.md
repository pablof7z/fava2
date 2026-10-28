# event-builder

A REPL for building, signing, verifying and inspecting Nostr events with fava2's own API. You write
the calls an app writes: `EventBuilder` drafts, `Scoped::sign`, `Event::verify`. Keep several events
and accounts at once, sign each event as the account you choose, and look at the result. Drafts use
`fava-event-builder`; signing asks the signer a scope carries. The app needs no relay and publishes
nothing, and it defines no function of its own: it mounts the modules of `fava`,
`fava-signer-local`, `fava-event-builder` and `fava-primitives`.

Run it with `cargo run -p fava2-event-builder`, or replay a script:

```sh
cargo run -p fava2-event-builder < examples/e2e/event-builder/scripts/objects.txt
```

## Build, sign and verify two events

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

$draft1 = EventBuilder::new().kind(1).content("hello world").tags([["t", "nostr"], ["client", "repl"]])
$draft2 = EventBuilder::new().kind(1)

$event1 = $as_alice.sign($draft1.finalize($alice))
$event2 = $as_bob.sign($draft2.finalize($bob))
$event1.verify()
```

`LocalSigner::generate()` makes a key held in memory and `public_key()` returns its account, which
prints as `{"npub":"npub1…","pubkey":"3bf0…"}`. A scope carries the signer it signs with; nothing
looks one up. A draft prints its seven fields, with the unset ones `null`:

```json
{"content":"hello world","created_at":null,"id":null,"kind":1,"pubkey":null,"sig":null,"tags":[["t","nostr"],["client","repl"]]}
```

Signing is two steps, as in fava. `$draft.finalize($alice)` returns the unsigned `Event` (it fails
`MissingKind` without a kind) and leaves the draft as it was. `$as_alice.sign(..)` asks the
scope's signer and returns the event signed. The two events are independent:
`$event1` is signed by `$alice` and `$event2` by `$bob`. `$event.verify()` is `Event::verify`: it
prints `null` when the event is valid and otherwise fails with `Id` (the id is not the hash of the
fields), `Unsigned` (no signature) or `Signature` (the signature is not the author's over the id).
Bind a failure to check it, as `scripts/tampering.txt` does:

```text
$v = $event_with_a_wrong_id.verify()
assert_eq!($v.message, "Id")
```

A value of a Rust type prints as one JSON value; read its fields with `.name`: `$event1.id`,
`$event1.tags.0.1`, `$alice.pubkey`. `$alice.npub` is the bech32 form of the account. A public key is always hex
inside another value.

The default scope has no signer in this app, so `$fava.default().sign($event1)` fails with
`NoSigner`. An app that puts a signer in the default scope (`$fava.apply(Scope::new().with_signer(..))`)
signs through `$fava.default()` and finalizes with `$fava.default().account()`.

## Methods take the draft by value

`EventBuilder`'s setters take `self`, as Rust builders do. A call prints the new draft and leaves
the variable as it was; chaining works and one binding keeps the result:

```text
$draft.kind(1)
{"content":"","created_at":null,"id":null,"kind":1,"pubkey":null,"sig":null,"tags":[]}
not bound: $draft is unchanged; $draft = $draft.kind(1) keeps it
$draft = $draft.kind(1).content("hi")
```

`EventBuilder::try_from({..})` makes a draft from a JSON object (`id`, `pubkey`, `created_at`,
`kind`, `tags`, `content`, `sig`; `null` leaves a field unset), and a `{` or `[` left open
continues on the next line:

```text
$draft = EventBuilder::try_from({
  "content": "hello world",
  "created_at": 10000,
  "tags": [["hello"]]
})
```

`.kind(1)`, `.content("..")`, `.tag(["t", "nostr"])`, `.tags([..])` and `.created_at(10000)` build
a draft. A string interpolates `${name.field}` (`"first row ${draft.tags.0}"`), `\$` is a literal
`$`, and a quoted `"$alice"` is the text `$alice`. `scripts/drafts.txt` runs these.

## Tag a draft with an account or an event

`.tag_pubkey($account)` adds a `p` row and `.tag_event($event)` adds the rows for a signed event: an
`a` row (replaceable or addressable events), an `e` row that carries the author after an empty
relay hint, and a `p` row for the author. The app chooses no tag: `fava-event-builder` does, and it
skips a row the draft already has, so tagging the same account or event again changes nothing. A row
written by hand with `.tag(["p", ".."])` is kept as written.

```text
$note = $as_alice.sign(EventBuilder::try_from({"kind": 1, "content": "hello"}).finalize($alice))
$reply = EventBuilder::new().kind(1).tag_event($note).tag_pubkey($bob)
```

`$reply.tags` is `[["e", "<note id>", "", "<alice>"], ["p", "<alice>"], ["p", "<bob>"]]`.
`scripts/tagging.txt` runs this flow, and its test checks the rows from outside.

## Reply to an event

`EventBuilder::reply($note)` takes a signed event and returns a draft with the reply's kind and
tags; set the content and sign it like any draft. A draft is not an event: `reply($draft)` fails
`expected Event, got EventBuilder`. For a kind 1 note `fava-event-builder` writes the NIP-10 marked
`e` rows and the `p` rows of the thread's authors; for any other kind it writes a kind 1111 NIP-22
comment with the root scope in uppercase tags and the parent in lowercase tags.

```text
$first = EventBuilder::reply($note).content("hi alice")
$first_event = $as_bob.sign($first.finalize($bob))
$second = EventBuilder::reply($first_event).content("hi both")
```

`$first.tags` is `[["e", "<note id>", "", "root", "<alice>"], ["p", "<alice>"]]` and `$second.tags`
is `[["e", "<note id>", "", "root", "<alice>"], ["e", "<first id>", "", "reply", "<bob>"],
["p", "<bob>"], ["p", "<alice>"]]`. `scripts/reply.txt` runs this flow. Replying to a kind 30023
article gives a kind 1111 comment whose tags are `[["A", "30023:<alice>:post"], ["K", "30023"],
["P", "<alice>"], ["a", "30023:<alice>:post"], ["e", "<article id>", "", "<alice>"], ["k", "30023"],
["p", "<alice>"]]`, and replying to that comment keeps its `A`, `K` and `P` rows; `scripts/comment.txt`
runs it. The tests check all the rows from outside the app.

## Build an event that does not verify

`.id(..)`, `.pubkey(..)` and `.sig(..)` set the fields `finalize` would otherwise fill, and
`finalize` keeps them as they are. `EventBuilder::from($event)` starts a draft from an event's
kind, tags and content. A signer signs the id as it stands, so signing does not repair a wrong id:

```text
$copy = EventBuilder::from($note).created_at($note.created_at)
$wrong_id = $copy.id("0000000000000000000000000000000000000000000000000000000000000000").finalize($alice)
$v = $wrong_id.verify()
assert_eq!($v.message, "Id")
$v = $copy.finalize($alice).verify()
assert_eq!($v.message, "Unsigned")
$v = $copy.sig($other.sig).finalize($alice).verify()
assert_eq!($v.message, "Signature")
```

An id that is not 64 hex digits is an error when the argument converts, not an event that fails
verification. `scripts/tampering.txt` runs this through the builder and its test checks that each
event fails `Event::verify` with the name the script expects.

## Errors

A call that returns `Err` can be bound: `$e = $draft.finalize($alice)` gives `{ "error": true,
"message": "MissingKind" }` and the script goes on, so `assert_eq!($e.error, true)` checks it. The
REPL's own errors (an unbound or moved variable, an argument that does not convert, a module that
is not mounted, a parse error) end a script with `line N: message` and exit status 1, even under a
binding.

## Statements and macros

| Statement | Effect |
| --- | --- |
| `use module::Item`, `use module::{A, B}` | Brings items of a mounted module into scope. |
| `$x = <expression>` | Binds the value and prints it. |
| `assert_eq!(a, b)`, `assert_ne!(a, b)` | Fails unless the two values are (not) equal, comparing the JSON each prints. |
| `assert!(<expression>)`, `assert!(a == b)` | Fails unless the expression is `true`, or the comparison holds. |
| `help!()`, `help!(path)`, `help!($x)` | Lists the forms and modules, an item's functions, or a value's methods. |
| `drop($x)` | Ends a value. |

A macro takes its arguments as written, without evaluating them, and is always available, as
Rust's standard macros are. The app defines none of these; they are the shared `e2e-repl`
language, whose README describes it. Tab completes names, methods, fields and module paths.

Scripts: `objects.txt` is the flow above with checks, `drafts.txt` covers JSON import over several
lines, a missing kind, by-value methods, tags, interpolation, line continuation and finalizing,
`tagging.txt` tags a draft with accounts and events, `reply.txt` replies to a note and to that
reply, `comment.txt` comments on a kind 30023 article and replies to that comment, and
`tampering.txt` builds events that fail `Event::verify`. The Cargo and Bazel tests run each script
against the real binary.
