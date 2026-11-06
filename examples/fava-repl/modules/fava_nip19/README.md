# fava_nip19

REPL binding of [`fava-nip19`](../../../../crates/fava-nip19/README.md): `encode`, `decode` and
`Nip19`. `Nprofile`, `Nevent` and `Naddr` have named fields in Rust, so the REPL writes them as
struct literals (`Nip19::Nprofile { public_key: $bob, relays: [..] }`); the other variants are
calls (`Nip19::Npub($bob)`). A decoded value prints as one JSON value. Scripts that use it:
[`nip19-events`](../../showcase/nip19-events/) and [`nip19-decode`](../../showcase/nip19-decode/);
neither needs a relay.

People pass Nostr links around as text: `npub1…`, `nevent1…`, `naddr1…`. An app makes that text when
its user taps "share" and reads it back when someone pastes one.

## Share a profile

An `npub` names Bob. An `nprofile` also names the relays his notes are on, so whoever opens it
knows where to look. With no relays, `encode_pubkey` gives the `npub`.

```text
$bob_signer = LocalSigner::generate()
$bob = $bob_signer.public_key()
$npub = encode(Nip19::Npub($bob))
$nprofile = Nip19::encode_pubkey($bob, ["wss://nos.lol", "wss://relay.damus.io"])
```

```rust
# use fava_nip19::Nip19;
# use fava_primitives::PublicKey;
# let author = PublicKey::from_byte_array([1; 32]);
assert!(Nip19::encode_pubkey(&author, Vec::<String>::new())?.starts_with("npub1"));
assert!(Nip19::encode_pubkey(&author, ["wss://relay.example"])?.starts_with("nprofile1"));
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Share a note and an article

`Nip19::encode_event` picks the format from the event. A note becomes an `nevent` with its id,
author, kind and relays. An article is addressable, so it becomes an `naddr` naming the author, the
kind and the `d` tag instead of the id, and the link still opens the article after an edit.

```text
$note = $bob_signer.sign(EventBuilder::new().kind(1).set_content("Slides from today's talk are up"))
$nevent = Nip19::encode_event($note, ["wss://nos.lol", "wss://relay.damus.io"])
decode($nevent)
# {"Nevent":{"author":"e4ce…","id":"0565…","kind":1,"relays":["wss://nos.lol","wss://relay.damus.io"]}}

$article = $bob_signer.sign(EventBuilder::new().kind(30023).set_content("How the talk went").tag(["d", "talk-recap"]))
decode(Nip19::encode_event($article, ["wss://nos.lol"]))
# {"Naddr":{"identifier":"talk-recap","kind":30023,"public_key":"e4ce…","relays":["wss://nos.lol"]}}
```

```rust
# use fava_nip19::Nip19;
# use fava_primitives::{Event, EventId, KIND_TEXT_NOTE, PublicKey, Tags, Timestamp};
# let event = Event {
#     id: EventId::from_byte_array([2; 32]),
#     pubkey: PublicKey::from_byte_array([1; 32]),
#     created_at: Timestamp::from_secs(1),
#     kind: KIND_TEXT_NOTE,
#     tags: Tags::new(),
#     content: String::new(),
#     sig: None,
# };
let link = Nip19::encode_event(&event, ["wss://relay.example"])?;
assert!(link.starts_with("nevent1"));
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Link to what a reply answers

An app showing a reply can link to the note it answers without fetching it: the reply's `e` row
holds the note's id and author. The `Nevent` is written as Rust writes it; the kind the row does not
hold is `null` (`None`).

```text
$reply = $bob_signer.sign(EventBuilder::reply($note).set_content("The video is up too"))
$parent = encode(Nip19::Nevent { id: $reply.tags.0.1, relays: [], author: $reply.tags.0.4, kind: null })
assert_eq!(decode($parent).Nevent.id, $note.id)
```

```rust,ignore
let parent = encode(&Nip19::Nevent { id, relays: vec![], author: Some(author), kind: None })?;
```

## Open a pasted link

Decoding gives the key and the relays to read it from; text that is not a link fails with a message
the app can show. [`nip19-decode`](../../showcase/nip19-decode/) also opens the published `npub`, a
deprecated `nrelay`, and text with a prefix NIP-19 does not define.

```text
$profile = decode("nprofile1qqsrhuxx8l9ex335q7he0f09aej04zpazpl0ne2cgukyawd24mayt8gpp4mhxue69uhhytnc9e3k7mgpz4mhxue69uhkg6nzv9ejuumpv34kytnrdaksjlyr9p")
# {"Nprofile":{"public_key":"3bf0c63f…","relays":["wss://r.x.com","wss://djbas.sadkb.com"]}}
$bad = decode("npub1notvalid")
assert_eq!($bad.message, "NIP-19 text has invalid Bech32 encoding or checksum")
```

```rust
# use fava_nip19::{Nip19, decode, encode};
# use fava_primitives::EventId;
# let input = encode(&Nip19::Nevent {
#     id: EventId::from_byte_array([2; 32]),
#     relays: vec!["wss://relay.example".into()],
#     author: None,
#     kind: Some(1),
# })?;
match decode(&input)? {
    Nip19::Npub(public_key) | Nip19::Nprofile { public_key, .. } => {
        println!("profile {public_key}");
    }
    Nip19::Nevent { id, relays, kind, .. } => {
        println!("event {id} (kind {kind:?}), try {relays:?}");
    }
    other => println!("not handled here: {other:?}"),
}
# Ok::<(), Box<dyn std::error::Error>>(())
```
