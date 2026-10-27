# nip19

Proposed REPL for encoding named events, account public keys and explicit values as NIP-19 text,
and reading the fields of decoded references. Commands project their inputs into `fava-nip19`
values and delegate encoding and decoding to that crate.

The app and the sessions below are not implemented. They depend on the shared `e2e-repl` design
for named events and accounts, whole-object references and field editing.

## Encode an account or event

This proposed session uses the shared account, event and signing commands:

```text
$bob = /account new
$npub = /encode $bob npub
$profile = /encode $bob nprofile --relay wss://relay.example

$event1 = /event new
$event1.kind = 30023
$event1.content = "A short article"
$event1.tags = [["d", "intro"]]
/sign $event1 $bob

$note = /encode $event1 note
$event = /encode $event1 nevent --relay wss://relay.example
$address = /encode $event1 naddr --relay wss://relay.example
```

`/encode <value> <format> [--relay <hint>...]` returns the encoded string, which can be bound and
passed to `/decode`. Format names are bare prefixes such as `nevent`; the `1` belongs to the
encoded text.

Account references supply their public key. Completed event references supply their stored id
for `note`, stored id, author and kind for `nevent`, and `Event::coordinate()` for `naddr`.
Drafts must first be completed through the shared event workflow; an event without a coordinate
cannot produce an `naddr`. Encoding reads the fields needed for the requested format and leaves
the event unchanged, including a stored id retained after deliberate field edits.

## Decode and use the fields

Continue the proposed session:

```text
$decoded = /decode $event
/expect $decoded.prefix nevent
/expect $decoded.id $event1.id
/expect $decoded.author $event1.pubkey
/expect $decoded.kind 30023
/expect $decoded.relays.0 wss://relay.example
/decode $address
```

`/decode <text>` displays an ordinary result record. Binding it captures that record for the
shared field-access and assertion commands. The record contains `prefix` and these fields:

| Prefix | Decoded fields |
| --- | --- |
| `npub` | `public_key` |
| `nsec` | `private_key` |
| `note` | `id` |
| `nprofile` | `public_key`, `relays` |
| `nevent` | `id`, `relays`, `author`, `kind` |
| `naddr` | `identifier`, `public_key`, `kind`, `relays` |
| `nrelay` | `relay` |

Keys and ids are lowercase hex. Kinds are numbers preserving the codec's full `u32` range;
absent `nevent` author and kind are `null`. Decoded results are snapshots of the supplied text.

## Encode explicit values and carry metadata

The proposed command also accepts scalar inputs within the requested identity family:

| Output format | Explicit input |
| --- | --- |
| `npub`, `nprofile` | Public-key hex, `npub` or `nprofile` text |
| `note`, `nevent` | Event-id hex, `note` or `nevent` text |
| `naddr` | `naddr` text or a `kind:pubkey:identifier` coordinate |
| `nsec` | Private-key hex or `nsec` text |
| `nrelay` | Relay text or `nrelay` text |

Continue the proposed session to re-encode a reference, then cover private keys and the
deprecated relay encoding:

```text
$again = /encode $event nevent
/expect $again $event
$keys = /key generate
$nsec = /encode $keys.private_key nsec
$private = /decode $nsec
/expect $private.private_key $keys.private_key
$relay = /encode wss://relay.example nrelay
$decoded_relay = /decode $relay
/expect $decoded_relay.relay wss://relay.example
```

Metadata from encoded input is carried into formats that represent it. Repeated `--relay` hints
replace carried hints; omitting the flag preserves them, or starts with an empty list when the
input has none. The flag applies to `nprofile`, `nevent` and `naddr`. Hints preserve their supplied
text, order and duplicates.

The shared engine will supply interactive help, completion, bindings and assertions, and replay
these same command lines as scripts. Codec and input-projection errors fail the command through
the shared error path.
