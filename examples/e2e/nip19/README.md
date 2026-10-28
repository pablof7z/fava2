# nip19

A REPL for turning keys, event ids and events into NIP-19 text, and decoding that text back into
fields. You write the calls an app writes against `fava-nip19`: `encode`, `decode`, the `Nip19`
values and `Nip19::encode_event`. The app needs no relay and publishes nothing, and it defines no
function of its own: it mounts the modules of `fava`, `fava-signer-local`, `fava-event-builder`,
`fava-primitives` and `fava-nip19`.

Run it with `cargo run -p fava2-nip19`, or replay a script:

```sh
cargo run -p fava2-nip19 < examples/e2e/nip19/scripts/events.txt
```

## Encode keys, ids and events

`encode` takes a `Nip19` value. `Nip19::Npub`, `Nip19::Nsec`, `Nip19::Note` and `Nip19::Nrelay`
make the values with one field; they take a key or id as hex or as its NIP-19 text. An event needs
no value of its own: `Nip19::encode_event` picks `naddr` for an addressable kind (30000 to 39999)
and `nevent` for every other kind, and returns the text.

```text
use fava::Scope
use fava_signer_local::LocalSigner
use fava_event_builder::EventBuilder
use fava_nip19::{Nip19, encode, decode}

$bob_signer = LocalSigner::generate()
$bob = $bob_signer.public_key()
$as_bob = $fava.scoped(Scope::new().with_signer($bob_signer))

$npub = encode(Nip19::Npub($bob))
$nsec = encode(Nip19::Nsec($bob_signer.private_key_bytes()))

$event1 = $as_bob.sign(EventBuilder::new().kind(1).content("hello").finalize($bob))
$note = encode(Nip19::Note($event1.id))
$nevent = Nip19::encode_event($event1, ["wss://a.example", "wss://b.example"])

$event2 = $as_bob.sign(EventBuilder::new().kind(30023).content("An article").tag(["d", "intro"]).finalize($bob))
$naddr = Nip19::encode_event($event2, ["wss://a.example"])
```

The relay list is the hints, kept in the order given. An addressable event with no `d` tag has the
empty identifier. Encoding leaves the event as it was.

## Decode and check the fields

`decode` returns a `Nip19`, which prints in serde's externally tagged form: the variant name holds
its fields. Keys and ids are hex, kinds are numbers, and an absent `nevent` author or kind is
`null`.

```text
$decoded = decode($nevent)
assert_eq!($decoded.Nevent.id, $event1.id)
assert_eq!($decoded.Nevent.author, $bob.pubkey)
assert_eq!($decoded.Nevent.kind, 1)
assert_eq!($decoded.Nevent.relays, ["wss://a.example", "wss://b.example"])
decode($naddr)
```

| Variant | Fields it prints |
| --- | --- |
| `Npub` | the public key |
| `Nsec` | the private key |
| `Note` | the event id |
| `Nprofile` | `public_key`, `relays` |
| `Nevent` | `id`, `relays`, `author`, `kind` |
| `Naddr` | `identifier`, `public_key`, `kind`, `relays` |
| `Nrelay` | the relay address |

Text that is not NIP-19 fails the call; `$e = decode("npub1notvalid")` captures it, and
`assert_eq!($e.message, "NIP-19 text has invalid Bech32 encoding or checksum")` checks it.
`scripts/decode.txt` decodes the published `nprofile` and `npub` examples and the error cases.

## What the language cannot write yet

`Nprofile`, `Nevent` and `Naddr` have named fields in Rust (`Nip19::Nprofile { public_key, relays }`),
and the input grammar has no syntax for a struct-like value. The REPL adds no helper in its place, so
a line cannot build an `nprofile` with relay hints, or an `nevent` or `naddr` from loose fields:
`decode` reads all of them, and `Nip19::encode_event` writes the last two from an event. The gap is
item 15 of the fava gaps in [E2E apps](../../../docs/specs/e2e-apps.md) (A75).

The checked scripts are `scripts/events.txt` and `scripts/decode.txt`; the tests replay both and
read the printed text back with `fava-nip19`.
