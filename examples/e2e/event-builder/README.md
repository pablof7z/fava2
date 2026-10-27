# event-builder

A REPL for building, inspecting and signing named Nostr events. Keep several drafts, edit their
fields through `fava-event-builder`, assign an author and inspect the signed result.

This README proposes the interface. The REPL and draft-inspection API are not implemented yet.

## Create and inspect a draft

```text
/builder new event1
/inspect event1
```

The new draft's current JSON is:

```json
{
  "id": null,
  "pubkey": null,
  "created_at": null,
  "kind": null,
  "tags": [],
  "content": "",
  "sig": null
}
```

Names identify objects in the session. `/inspect` reads the named object's current fields;
`$name = /inspect event1` also captures that result for later checks.

## Edit, choose an author and sign

Continue with `event1`:

```text
/set event1 --kind 1000 --content "hello world" --created-at 10000
/builder tag event1 hello
/builder tags event1 "[[\"t\",\"nostr\"],[\"client\",\"event-builder\"]]"
$alice = /key generate
/account add-signer $alice.private_key
/set event1 --pubkey $alice.public_key
/sign event1
$signed = /inspect event1
/expect $signed.pubkey == $alice.public_key
/expect $signed.kind == 1000
/expect $signed.created_at == 10000
/expect $signed.content == "hello world"
/expect $signed.tags.0.0 == hello
/expect $signed.tags.1.1 == nostr
```

The shared key and account commands create an account with an attached local signer. Assigning
its public key makes it this draft's author. `/sign` finalizes the draft and asks that author's
signer to sign the event; `/inspect event1` then shows the resulting event, including its id and
signature. `id`, `pubkey` and `sig` use the event's hexadecimal JSON representation.

Finalization uses the explicit creation time or the current time and asks `fava-primitives` to
calculate the id. `/builder finalize <name>` exposes the unsigned event when you want to inspect
it before signing.

## Import JSON and complete it

The REPL parses JSON text and passes the object to `EventBuilder::from`. This session also shows
that a missing-kind failure leaves the draft available for correction:

```text
$alice = /key generate
/account add-signer $alice.private_key
/builder from event2 "{\"content\":\"hello world\",\"created_at\":10000,\"tags\":[[\"hello\"]]}"
/set event2 --pubkey $alice.public_key
$e = /builder finalize event2
/expect $e.error == true
/expect $e.message == MissingKind
/set event2 --kind 1
$unsigned = /builder finalize event2
/expect $unsigned.sig == null
/sign event2
$signed = /inspect event2
/expect $signed.id == $unsigned.id
/expect $signed.pubkey == $alice.public_key
/expect $signed.created_at == 10000
/expect $signed.tags.0.0 == hello
```

At a terminal, `/builder from event2` prompts for the missing JSON argument. Enter the object
directly at that prompt, with ordinary JSON quotes. The escaped form above keeps the whole
object in one argument when replaying commands as a script.

## Commands

| Command | Effect |
| --- | --- |
| `/builder new <name>` | Creates a named draft. |
| `/builder from <name> <json>` | Creates a named draft from a JSON object. |
| `/inspect <name>` | Returns the current draft or event as JSON. |
| `/set <name> [--kind <number>] [--content <text>] [--created-at <seconds>] [--pubkey <hex>]` | Edits draft fields or assigns its author. |
| `/builder tag <name> <tag-name> [value...]` | Appends one tag row. |
| `/builder tags <name> <json>` | Appends a JSON array of tag rows, in order. |
| `/builder finalize <name>` | Completes the draft as an unsigned event and returns it. |
| `/sign <name>` | Finalizes a draft if needed, signs the event and keeps the signed result under the same name. |

## How the REPL uses the crates

Each name refers to a draft and its optional author, or to the completed `Event`. Field commands
edit the builder; inspection derives those fields from the builder's proposed public JSON view.
The REPL supplies the author's public key to `finalize` and uses the shared account owner for
signing, just as the existing account REPL does:

```rust
let event = builder.finalize(author)?;
let signed = session.fava().default().sign(event).await?;
```

## Run interactively or replay commands

The proposed package is `fava2-event-builder`:

```sh
cargo run -p fava2-event-builder
cargo run -p fava2-event-builder < commands.txt
```

Save the create/inspect and edit/sign commands together, or the complete JSON session, as
`commands.txt` to replay it. The shared `e2e-repl` engine supplies editing, completion, `/help`,
variables, account commands and assertions. Script input uses the same commands and stops at the
first unexpected failure with a nonzero exit status.
