# nip19

People pass Nostr links around as text: `npub1…`, `nevent1…`, `naddr1…`. A client makes that text
when its user taps "share", and reads it back when someone pastes one. Here Bob shares his
profile, a note and an article, links to the note a reply answers, and a client opens a profile
link and rejects text that is not a link. None of it needs a relay.

The lines are [`fava-repl`](../../README.md)'s language; the formats and the `Nip19` values are
in [`fava-nip19`'s README](../../../../crates/fava-nip19/README.md).

```sh
tools/bazelw run //examples/fava-repl:fava-repl < examples/fava-repl/showcase/nip19-events/nip19-events.fava
```

## Share a profile

```text
$bob_signer = LocalSigner::generate()
$bob = $bob_signer.public_key()

$npub = encode(Nip19::Npub($bob))
$nprofile = Nip19::encode_pubkey($bob, ["wss://nos.lol", "wss://relay.damus.io"])
# "nprofile1qqswfnsz5k0kca3k…"
```

The `npub` names Bob. The `nprofile` also names the relays his notes are on, so whoever opens it
knows where to look. With no relays, `encode_pubkey` gives the `npub`.

## Share a note and an article

`Nip19::encode_event` picks the format from the event. A note becomes an `nevent` with its id,
author, kind and relays:

```text
$note = $bob_signer.sign(EventBuilder::new().kind(1).set_content("Slides from today's talk are up"))
$nevent = Nip19::encode_event($note, ["wss://nos.lol", "wss://relay.damus.io"])
$link = decode($nevent)
# {"Nevent":{"author":"e4ce…","id":"0565…","kind":1,"relays":["wss://nos.lol","wss://relay.damus.io"]}}
```

An article is addressable, so it becomes an `naddr` that names Bob, the kind and the `d` tag
instead of the id. The link still opens the article after Bob edits it:

```text
$article = $bob_signer.sign(EventBuilder::new().kind(30023).set_content("How the talk went").tag(["d", "talk-recap"]))
$naddr = Nip19::encode_event($article, ["wss://nos.lol"])
$address = decode($naddr)
# {"Naddr":{"identifier":"talk-recap","kind":30023,"public_key":"e4ce…","relays":["wss://nos.lol"]}}
```

## Link to what a reply answers

A client showing a reply can link to the note it answers without fetching it: the reply's `e`
row holds the note's id and author. The `Nevent` is written as Rust writes it, and the kind the
row does not hold is `null`:

```text
$reply = $bob_signer.sign(EventBuilder::reply($note).set_content("The video is up too"))
$parent = encode(Nip19::Nevent { id: $reply.tags.0.1, relays: [], author: $reply.tags.0.4, kind: null })
assert_eq!(decode($parent).Nevent.id, $note.id)
```

[`nip19-events`](../../showcase/nip19-events/) checks that every link decodes back to the fields it came from, and its test
decodes them again with `fava-nip19` outside the REPL.

## Open a pasted link

Someone pastes a profile link, the one NIP-19 publishes. Decoding gives the key and the relays
to read it from; text that is not a link fails with a message the client can show:

```text
$profile = decode("nprofile1qqsrhuxx8l9ex335q7he0f09aej04zpazpl0ne2cgukyawd24mayt8gpp4mhxue69uhhytnc9e3k7mgpz4mhxue69uhkg6nzv9ejuumpv34kytnrdaksjlyr9p")
# {"Nprofile":{"public_key":"3bf0c63f…","relays":["wss://r.x.com","wss://djbas.sadkb.com"]}}
$bad = decode("npub1notvalid")
assert_eq!($bad.message, "NIP-19 text has invalid Bech32 encoding or checksum")
```

[`nip19-decode`](../../showcase/nip19-decode/) also opens the published `npub`, a deprecated `nrelay`, and text with a
prefix NIP-19 does not define.
