# event-builder

A REPL for assembling unsigned Nostr events with `fava-event-builder`. Start a draft with fields
or a JSON object, edit it, then finalize for an author's public key and inspect the event.

This README proposes the interface. The REPL is not implemented yet.

## Build and inspect an event

One draft stays current across commands. `/builder new` starts a new draft; field commands edit
it. `/builder finalize` returns the event and keeps the draft available.

```text
$key = /key generate
/builder new
/builder kind 1000
/builder content "hello world"
/builder tag hello
/builder tags "[[\"t\",\"nostr\"],[\"client\",\"event-builder\"]]"
/builder created-at 10000
$event = /builder finalize $key.public_key_hex
/expect $event.author $key.public_key
/expect $event.kind 1000
/expect $event.created_at 10000
/expect $event.content "hello world"
/expect $event.tags.0.0 hello
/expect $event.tags.1.1 nostr
$again = /builder finalize $key.public_key_hex
/expect $again.id $event.id
```

Finalization supplies the author, uses the explicit creation time or the current time, and asks
`fava-primitives` to calculate the id. With a fixed timestamp, the same draft and author produce
the same id, as the last check shows.

The result has `id`, `author`, `kind`, `created_at`, `content` and `tags`. IDs are full hexadecimal
strings; authors are `npub` strings. `$event` retains this result for later checks.

## Import JSON and complete it

`/builder from` starts a draft from a JSON object. The REPL parses the text and passes the
resulting object to `EventBuilder::from`.

```text
$key = /key generate
/builder from "{\"content\":\"hello world\",\"created_at\":10000,\"tags\":[[\"hello\"]]}"
/expect-failure /builder finalize $key.public_key_hex
/builder kind 1
$event = /builder finalize $key.public_key_hex
/expect $event.kind 1
/expect $event.created_at 10000
/expect $event.author $key.public_key
/expect $event.content "hello world"
/expect $event.tags.0.0 hello
```

The first finalization reports the missing required `kind`. Setting it completes the same
draft; the supplied timestamp and tag survive.

At a terminal, run `/builder from` without its argument to be prompted for JSON. Enter the
object directly at that prompt, with ordinary JSON quotes. The escaped form above keeps the
whole object in one argument when replaying commands as a script.

## Edit the draft

| Command | Effect |
| --- | --- |
| `/builder new` | Starts a new draft. |
| `/builder from <json>` | Starts a new draft from a JSON object. |
| `/builder kind <number>` | Sets the kind. |
| `/builder content <text>` | Sets the content. Quote text containing spaces. |
| `/builder tag <name> [value...]` | Appends one tag row. |
| `/builder tags <json>` | Appends a JSON array of tag rows, in order. |
| `/builder created-at <seconds>` | Sets the Unix creation timestamp. |
| `/builder finalize <public-key>` | Finalizes for a hexadecimal public key. |

## How the REPL uses the crate

Commands keep an `EventBuilder` as session state and call its public methods. JSON parsing is
the REPL's input work; finalization belongs to `fava-event-builder`:

```rust
let object: serde_json::Value = serde_json::from_str(json_text)?;
let builder = EventBuilder::from(object)?;
let builder = builder.kind(1);
let event = builder.finalize(pubkey)?;
```

## Run interactively or replay commands

The proposed package is `fava2-event-builder`:

```sh
cargo run -p fava2-event-builder
cargo run -p fava2-event-builder < commands.txt
```

Save either session above as `commands.txt` to replay it. The shared `e2e-repl` engine supplies
editing, completion, `/help`, variables and assertions. Script input uses the same commands and
stops at the first unexpected failure with a nonzero exit status.
