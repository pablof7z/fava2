# fava-primitives

Nostr's core types in Rust, with the NIP-01 rules over them. Parse an event from JSON, verify its
id and signature, read its tags and address, and test it against subscription filters. Covers
events, event ids, public keys, signatures, kinds, tags, timestamps, relay URLs and filters. Values
are plain data, and every operation is synchronous and local.

## Receive, verify and use an event

```rust
# use fava_primitives::*;
# fn main() {}
/// Handles the JSON of one event received from a relay.
fn accept(text: &str, watching: &FilterSnapshot) -> Result<(), Box<dyn std::error::Error>> {
    let event: Event = serde_json::from_str(text)?;
    event.verify()?; // the id matches the fields and the signature is the author's

    if let Some(address) = event.coordinate() {
        println!("replaceable or addressable: {address}"); // e.g. 30023:<pubkey>:my-article
    }
    let topics = hashtags(&event);
    if matches_filter(&event, watching) {
        println!("{} matches, topics {topics:?}", event.id);
    }
    Ok(())
}
```

- `Event` serializes to and from the NIP-01 object `{ id, pubkey, created_at, kind, tags, content,
  sig }`. `sig` is `Option<Signature>` and is `None` while the event is unsigned.
- `event.verify()` checks that `id` is the SHA-256 of the NIP-01 serialization
  `[0, pubkey, created_at, kind, tags, content]` and that `sig` is the author's BIP-340 signature
  over `id`. The error says which check failed: `VerifyError::Id`, `Unsigned` or `Signature`.
- `compute_id` (also `event.compute_id()`) calculates that id from the fields:

  ```rust
  # use fava_primitives::*;
  # let author = PublicKey::from_byte_array([1; 32]);
  let id = compute_id(
      &author,
      &Timestamp::from_secs(1_700_000_000),
      KIND_TEXT_NOTE,
      &Tags::from_list(vec![Tag::hashtag("nostr")]),
      "hello nostr",
  );
  ```

- `event.coordinate()` gives the `Coordinate` (`kind:pubkey:identifier`) of a replaceable or
  addressable event and `None` for any other. For an addressable event the identifier is its first
  `d` tag's value, empty when there is no `d` tag. `Coordinate` parses back from its text, and its
  identifier may contain colons.

## Types

- **`EventId`, `PublicKey`, `Signature`**: 32, 32 and 64 bytes. Text form is hex, in `Display`,
  `FromStr`, `from_hex`/`to_hex` and serde: parsing accepts either case, output is lowercase. Public
  keys are hex wherever they appear, including `p` tags and `public_keys`.
- **Kinds**: a plain `u16`. Constants such as `KIND_TEXT_NOTE` and `KIND_METADATA` name the common
  ones. Replaceable kinds are 0, 3 and 10000 to 19999, ephemeral 20000 to 29999, addressable 30000
  to 39999; `is_replaceable(kind)`, `is_ephemeral(kind)` and `is_addressable(kind)` report the class.
- **`Timestamp`**: whole seconds since the Unix epoch (`from_secs`, `as_secs`, `now`).
- **`Tag`, `Tags`**: a `Tag` is a non-empty array of strings whose first element is the name.
  Constructors build the standard tags and custom ones; `Tag::hashtag` lowercases its value. `Tags`
  reads typed event references, coordinates, the identifier and the expiration.
- **Mapping functions**: `ids`, `authors`, `event_ids`, `public_keys`, `coordinates`, `hashtags`
  and `identifier` each read the values an `Event` names, as `fn(&Event) -> _`, the shape
  `fava`'s `flat_map` takes: `subscribe(filter).flat_map(event_ids)`.
- **`RelayUrl`**: a `ws` or `wss` URL. Parsing normalizes scheme, host and default port, so
  equivalent spellings compare, order and hash equal; `as_str()` keeps a trailing slash only if the
  input had one.

  ```rust
  # use fava_primitives::RelayUrl;
  # fn main() -> Result<(), Box<dyn std::error::Error>> {
  assert_eq!(RelayUrl::parse("wss://relay.example")?, RelayUrl::parse("WSS://Relay.Example:443/")?);
  # Ok(())
  # }
  ```

## Filters

`FilterSnapshot` is one NIP-01 subscription filter: `ids`, `authors`, `kinds`, `since`, `until`, `limit`
and single-letter tag sets. Chained methods set them, with singular and plural forms for ids,
authors, kinds, event and public-key references, hashtags, identifiers and coordinates, and
`custom_tag` for other single letters. A filter serializes to the NIP-01 JSON for a subscription
request.

```rust
# use fava_primitives::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let author = PublicKey::from_byte_array([1; 32]);
let filter = FilterSnapshot::new()
    .kind(KIND_TEXT_NOTE)
    .author(author)
    .hashtag("nostr")
    .since(Timestamp::from_secs(1_700_000_000))
    .limit(50);
let request = serde_json::to_string(&filter)?; // NIP-01 filter JSON
# assert!(request.contains(r##""#t":["nostr"]"##));
# Ok(())
# }
```

`matches_filter(&event, &filter)` reports whether an event satisfies `ids`, `authors`, `kinds`,
`since`, `until` and the tag sets. `limit` is ignored; applying it belongs to whoever collects the
matches. An absent field is unconstrained; a present, empty `ids`, `authors`, `kinds` or tag set matches
nothing, and `FilterSnapshot::matches_nothing()` reports it.

To test one event against many filters, prepare it once. `PreparedEvent::matches` gives the same
answers as `matches_filter`.

```rust
# use fava_primitives::*;
# let author = PublicKey::from_byte_array([1; 32]);
# let event = Event { id: EventId::from_byte_array([0; 32]), pubkey: author, created_at: Timestamp::from_secs(1), kind: KIND_TEXT_NOTE, tags: Tags::from_list(vec![Tag::hashtag("nostr")]), content: "hello".into(), sig: None };
let subscriptions = [FilterSnapshot::new().hashtag("nostr"), FilterSnapshot::new().kind(KIND_METADATA)];

let prepared = PreparedEvent::new(&event);
let hits: Vec<&FilterSnapshot> = subscriptions.iter().filter(|f| prepared.matches(f)).collect();
# assert_eq!(hits.len(), 1);
```

`prepared.tag_values()` yields each distinct pair of single-letter tag name and first value found
in the event's tags, for tag-based lookups.

## Swift

With the `uniffi` feature the crate projects its values and `Event` for Swift through
`fava-uniffi`; a Rust app sees none of it, with the feature on or off. `PublicKey`, `EventId`,
`Signature` and `RelayUrl` are Swift objects built only by `fromHex` or `parse`, which throw on
malformed text, with `toHex()` or `asStr()`, equality and hashing from Rust. See
[Swift bindings](../../docs/specs/swift-bindings.md).
