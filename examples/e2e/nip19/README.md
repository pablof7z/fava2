# nip19

An interactive REPL for turning accounts, events and explicit values into NIP-19 strings, and
decoding those strings into readable fields. It uses `fava-nip19` for all seven encodings.

**Design only:** the app is not implemented. The shared commands it mounts exist in `e2e-repl`
(`/account new`, `/event new`, `$event1.kind = …`, `/event sign`, `/inspect`; see the
[event-builder](../event-builder/README.md)); `/encode` and `/decode` do not. All sessions below
describe the proposed interface.

Commands read the named object's fields or parse the supplied text, then call `fava-nip19`.
Encoding returns a string; decoding displays a record whose fields you can bind and check.

## Encode an account or event

Use `/encode <value> <format> [--relay <hint>...]`. Format names are bare prefixes such as
`nevent`; the `1` belongs to the encoded string. Bind a result with `$name =` to use it later.

```text
$bob = /account new
$npub = /encode $bob npub
$profile = /encode $bob nprofile --relay wss://relay.example

$event1 = /event new
$event1.kind = 30023
$event1.content = "A short article"
$event1.tags = [["d", "intro"]]
/event sign $event1 $bob

$note = /encode $event1 note
$event = /encode $event1 nevent --relay wss://relay.example
$address = /encode $event1 naddr --relay wss://relay.example
```

An account supplies its public key for `npub` or `nprofile`. An event must be completed before
encoding: `note` uses its stored id, `nevent` adds its author and kind, and `naddr` requires its
coordinate. Encoding leaves the event unchanged, including its stored id after deliberate field
edits.

## Decode and use the fields

Use `/decode <text>` with an encoded string or a variable holding one. Continue the session:

```text
$decoded = /decode $event
/expect $decoded.prefix == nevent
/expect $decoded.id == $event1.id
/expect $decoded.author == $event1.pubkey
/expect $decoded.kind == 30023
/expect $decoded.relays.0 == wss://relay.example
/decode $address
```

Every decoded record contains `prefix` and these fields:

| Prefix | Decoded fields |
| --- | --- |
| `npub` | `public_key` |
| `nsec` | `private_key` |
| `note` | `id` |
| `nprofile` | `public_key`, `relays` |
| `nevent` | `id`, `relays`, `author`, `kind` |
| `naddr` | `identifier`, `public_key`, `kind`, `relays` |
| `nrelay` | `relay` |

Keys and ids are lowercase hex. Kinds are numbers covering the full `u32` range; absent `nevent`
author and kind are `null`. Bound results are snapshots.

## Convert existing strings and supply relay hints

`/encode` also accepts these text inputs:

| Output format | Explicit input |
| --- | --- |
| `npub`, `nprofile` | Public-key hex, `npub` or `nprofile` text |
| `note`, `nevent` | Event-id hex, `note` or `nevent` text |
| `naddr` | `naddr` text or a `kind:pubkey:identifier` coordinate |
| `nsec` | Private-key hex or `nsec` text |
| `nrelay` | Relay text or `nrelay` text |

Re-encode the stored string to keep its metadata. Private keys can come from `/key generate`:

```text
$again = /encode $event nevent
/expect $again == $event
$keys = /key generate
$nsec = /encode $keys.private_key nsec
$private = /decode $nsec
/expect $private.private_key == $keys.private_key
$relay = /encode wss://relay.example nrelay
$decoded_relay = /decode $relay
/expect $decoded_relay.relay == wss://relay.example
```

Metadata is carried into formats that represent it. For `nprofile`, `nevent` and `naddr`, add
`--relay <hint>` repeatedly to replace the carried relay hints. Omitting the flag keeps them,
or starts with an empty list when the input has none. Hints retain their text, order and
duplicates. `nrelay` is supported as a deprecated NIP-19 format.

The same commands will work interactively and in scripts, with shared `/help`, completion,
bindings and assertions. A malformed encoding or incompatible input fails the command; scripts
stop at the first unexpected failure.
