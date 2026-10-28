# event-builder

A REPL for building, editing, signing, validating and inspecting Nostr events. Keep several events
and accounts at once, edit event fields by assignment, sign each event as the account you choose,
check that an event verifies, and look at the result. Drafts use `fava-event-builder`; signing goes through the account owner
`fava-accounts`. The app needs no relay and publishes nothing.

Run it with `cargo run -p fava2-event-builder`, or replay a script:

```sh
cargo run -p fava2-event-builder < examples/e2e/event-builder/scripts/objects.txt
```

## Build, sign and inspect two events

```text
$alice = /account new
$bob = /account new

$event1 = /event new
$event2 = /event new

$event1.kind = 1
$event1.content = "hello world"
$event1.tags = [["t", "nostr"]]
$event1.tags << ["client", "repl"]

$event2.kind = 1

/event sign $event1 $alice
/event sign $event2 $bob
/inspect $event1
```

`/account new` makes a key, attaches it as a local signer and returns the account; it selects
nothing. `/event new` returns an empty draft. A draft shows its four editable fields:

```json
{"content":"","created_at":null,"kind":null,"tags":[]}
```

A variable that holds an account or an event holds a reference, not a copy: `$event1`, `$event1.kind`
and `$event1.tags.0.1` always read the event's current state, and `$alice.pubkey` reads the account.
`/inspect $event1` prints a frozen copy; `$before = /inspect $event1` keeps it, and later edits do
not change it.

`/event sign $event $account` finalizes a draft with the account's public key, signs it with that
account's signer alone, and returns the event, which now shows `id`, `pubkey` and `sig`. A
finished event is signed as it stands. The two events above are independent; `$event1` is
signed by `$alice` and `$event2` by `$bob`. Their results verify with `Event::verify`, which
`scripts/objects.txt`'s test does from outside the app.

The account is optional: `/event sign $event` signs through `fava.default()`, and that scope's
account (`Scoped::account()`) finalizes a draft and signs. No command in this app sets that
account, so omitting it fails here: a finished event fails with `NoAccount`, and a draft fails with
`no account to finalize the draft: /event sign <event> <account>` and stays unchanged. An app that
puts an account in the default scope (`fava.apply(Scope::new().with_account(..))` in `configure`) makes the
omitted form sign as it. The current account that `/account select` chooses is not used for signing.

`/event validate $event` calls `Event::verify` and changes nothing. A valid event is returned as it
is; an invalid one fails the command with what does not verify: `Id` (the id is not the hash of the
fields), `Unsigned` (no signature) or `Signature` (the signature is not the author's over the id).
The id is checked first, so an edited unsigned event reports `Id`. A draft is not an event and
fails with `a draft is not an event; /event sign finalizes it`. Bind a failure to check it:

```text
$event1.content = "edited"
$v = /event validate $event1
/expect $v.message == Id
```

## Edit

`$event.field = <JSON or $reference>` replaces one field and `$event.field << <JSON or $reference>`
appends one item to a list. Everything after `=` or `<<` is one JSON value (`1`, `"hello world"`,
`[["t","nostr"]]`, `null`) or one `$` reference. A quoted `"$alice"` is the text `$alice`, not a
reference; a string interpolates `${alice.npub}`, and `\$` is a literal `$`.

An assignment prints the value assigned, not the edited event, and `$k = $event.kind = 1` binds
that value:

```text
$event1.kind = 1
1
```

Appending prints the edited event. `$event1` and `$event1.kind` read the event as it is now.

A draft has `kind`, `content`, `tags` and `created_at`; `kind` and `created_at` accept `null`.
A finished event has `id`, `pubkey`, `created_at`, `kind`, `tags`, `content` and `sig`, and every
one is editable. An edit changes only the field you assign. A signed event keeps its `id` and
`sig`, even when the edit makes it invalid, and signing it again signs the `id` it has:

```text
/event sign $event1 $alice
$event1.content = "edited"
/inspect $event1
```

The inspection shows the new content with the old `id` and `sig`; `Event::verify` reports the
`id` does not match, and `scripts/tampering.txt` checks that. An edit that cannot become a valid
draft or event, such as `$event1.kind = "one"`, leaves the event as it was.

### Tag a draft with an account or an event

Appending an account to a draft's `tags` calls `EventBuilder::tag_pubkey`, and appending a signed
event calls `EventBuilder::tag_event`. The app chooses no tag: `fava-event-builder` adds a `p`
row for the account, and for an event an `a` row (replaceable or addressable events), an `e` row
that carries the author after an empty relay hint, and a `p` row for the author. It skips a row the
draft already has, so appending the same account or event again changes nothing. A row written
by hand with `$draft.tags << ["p", "..."]` is kept as written.

```text
$note = /event from {"kind": 1, "content": "hello"}
/event sign $note $alice
$reply = /event new
$reply.kind = 1
$reply.tags << $note
$reply.tags << $bob
```

`$reply.tags` is now `[["e", "<note id>", "", "<alice>"], ["p", "<alice>"], ["p", "<bob>"]]`.
A draft cannot be appended as the tagged event (sign it first), only a draft takes an account or an event, and an
account or an event can only be appended to `tags`; each of those is an error that changes
nothing. `scripts/tagging.txt` runs this flow, and its test checks the rows from outside.

### Reply to an event

`/event reply $note` calls `EventBuilder::reply` with a signed event and returns a new draft with the
reply's kind and tags; set the content and sign it like any draft. The app chooses nothing: for a
kind 1 note `fava-event-builder` writes the NIP-10 marked `e` rows and the `p` rows of the thread's
authors; for any other kind it writes a kind 1111 NIP-22 comment with the root scope in uppercase
tags and the parent in lowercase tags. A draft cannot be replied to (sign it first).

```text
$note = /event from {"kind": 1, "content": "hello"}
/event sign $note $alice
$first = /event reply $note
$first.content = "hi alice"
/event sign $first $bob
$second = /event reply $first
$second.content = "hi both"
```

`$first.tags` is `[["e", "<note id>", "", "root", "<alice>"], ["p", "<alice>"]]` and `$second.tags`
is `[["e", "<note id>", "", "root", "<alice>"], ["e", "<first id>", "", "reply", "<bob>"],
["p", "<bob>"], ["p", "<alice>"]]`. `scripts/reply.txt` runs this flow, and its test checks the rows
from outside.

Replying to a kind 30023 article gives `$comment.tags` of `[["A", "30023:<alice>:post"], ["K", "30023"],
["P", "<alice>"], ["a", "30023:<alice>:post"], ["e", "<article id>", "", "<alice>"], ["k", "30023"],
["p", "<alice>"]]`; replying to that comment keeps its `A`, `K` and `P` rows and adds
`["e", "<comment id>", "", "<bob>"]`, `["k", "1111"]` and `["p", "<bob>"]`. `scripts/comment.txt`
runs this flow, and its test checks the rows from outside.

To expect a failure, bind it: a failed command or edit binds `{ error, message }` and the script
goes on.

```text
$draft = /event from {
  "content": "hello world",
  "created_at": 10000,
  "tags": [["hello"]]
}
$e = /event sign $draft $alice
/expect $e.error == true
/expect $e.message == MissingKind
$draft.kind = 1
/event sign $draft $alice
```

`/event from <json>` gives the object to `EventBuilder::from`; a draft
without a kind is accepted and signing it fails with `MissingKind`, leaving the draft as it was.
The object is an ordinary argument: a `{` or `[` left open continues on the next line, at a
terminal and in a script. Strings inside it interpolate `${reference}`. At a terminal,
`/event from` with no argument asks for the JSON; type it with ordinary quotes. A signing error or timeout keeps the
finalized event, with its time and `id`, so signing again signs the same event.

## Commands

| Command | Effect |
| --- | --- |
| `/event new` | Makes an empty draft and returns it. |
| `/event from <json-text>` | Makes a draft from a JSON object's text. |
| `/event reply <event>` | Makes a draft that replies to a finished event, with the tags `EventBuilder::reply` chooses. |
| `/event sign <event> [account]` | Signs an event as an account; finalizes a draft first. Without an account `fava.default()` signs, and its account finalizes a draft; it has none here, so omitting fails. |
| `/event validate <event>` | Verifies a finished event's id and signature; returns it unchanged or fails with `Id`, `Unsigned` or `Signature`. |
| `/inspect <reference>` | Prints a frozen copy of an event or account. |
| `/account new` | Makes an account with a local signer. |
| `/account add-signer <private-key>`, `/account select <public-key>` | Account commands shared with the other apps. |
| `/key generate` | A disposable key pair. |
| `/expect <a> == <b>` | Fails unless the comparison holds; `!=` also works. |

The app defines none of these. It mounts the shared `e2e-repl` commands, which define
`/event new|from|reply|sign|validate`, `/account` and `/inspect`. The `account` app mounts the same
`/event` and defines its own `/publish`, and `replaceable-update` and `relay-query-routing-explorer` their own
`/event publish`, pending consolidation. `/help` prints the tree, and the line
forms (`$name = /command`, `$name.field = value`, `$name.field << value`).

Scripts: `objects.txt` is the flow above with checks, `editing.txt` covers JSON import over several lines,
correcting a missing kind, nulls, replacement, ordered appends, interpolation, line continuation and failed edits,
`tagging.txt` appends accounts and events to a draft, `reply.txt` replies to a note and to that reply, `comment.txt` comments on a kind 30023 article and replies to that comment, and
`tampering.txt` edits a signed event and validates it after each edit. The Cargo and Bazel tests run each script against the
real binary.
