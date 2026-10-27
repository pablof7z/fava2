# fava-primitives

Nostr's core data types and the pure rules over them, in Rust: events, event ids, public keys,
signatures, kinds, tags, timestamps, relay URLs, filters, and NIP-01 filter matching.

Everything is plain values with no I/O. Parsing an event from JSON, hashing it,
verifying it and testing it against a subscription filter are synchronous and local.

The crate has no dependency on the external `nostr` crate.

## Events

`Event` is the NIP-01 event object: `id`, `pubkey`, `created_at`, `kind`, `tags`, `content` and
`sig: Option<Signature>`. It implements `Serialize` and `Deserialize` as that JSON object. `sig` is
`None` while a locally built event waits for a signer.

`compute_id` calculates the id from an event's fields:

```rust
# use fava_primitives::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let author = PublicKey::from_hex(
    "79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798",
)?;
let id = compute_id(
    &author,
    &Timestamp::from_secs(1_700_000_000),
    &Kind::TEXT_NOTE,
    &Tags::from_list(vec![Tag::hashtag("nostr")]),
    "hello nostr",
);
# assert_eq!(id.as_bytes().len(), 32);
# Ok(())
# }
```

The id is SHA-256 over the NIP-01 serialization `[0, pubkey, created_at, kind, tags, content]`;
`compute_id()` recomputes it.

### Verifying

`event.verify()` checks that `id` is the hash of the fields and that `sig` is the author's BIP-340
signature over `id`. It fails with `VerifyError::Id`, `VerifyError::Unsigned` or
`VerifyError::Signature`.

```rust
# use fava_primitives::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let author = PublicKey::from_hex(
#     "79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798",
# )?;
# let mut event: Event = serde_json::from_value(serde_json::json!({"id": "00".repeat(32), "pubkey": author, "created_at": 1, "kind": 1, "tags": [], "content": "hi", "sig": null}))?;
# event.id = event.compute_id();
# let text = serde_json::to_string(&event)?;
let received: Event = serde_json::from_str(&text)?;
let verdict = received.verify(); // Err(VerifyError::Unsigned): this event has no `sig`
# assert_eq!(verdict, Err(VerifyError::Unsigned));
# Ok(())
# }
```

### Replaceable and addressable events

`event.coordinate()` returns the event's `Coordinate` (`kind:pubkey:identifier`) when its kind is
replaceable or addressable, and `None` for an ordinary event. For an addressable event the
identifier is the value of its first `d` tag. Replaceable kinds are 0, 3 and 10000 to 19999;
addressable kinds are 30000 to 39999; ephemeral kinds are 20000 to 29999. Every other kind is
ordinary.

```rust
# use fava_primitives::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let author = PublicKey::from_hex(
#     "79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798",
# )?;
# let article: Event = serde_json::from_value(serde_json::json!({"id": "00".repeat(32), "pubkey": author, "created_at": 1, "kind": 30023, "tags": [["d", "my-article"]], "content": "# Title\n\nBody", "sig": null}))?;

let coordinate = article.coordinate().unwrap();
assert_eq!(coordinate.to_string(), format!("30023:{author}:my-article"));
assert_eq!(coordinate, coordinate.to_string().parse()?);
# Ok(())
# }
```

A coordinate splits into at most three parts, so its identifier may contain colons.

## Values

| Type | Contents |
| --- | --- |
| `EventId`, `PublicKey`, `Signature` | 32, 32 and 64 bytes. `from_hex`/`to_hex`, `FromStr`/`Display`, and serde as hex strings. Hex parses in either case and prints lowercase. |
| `Kind` | A `u16`. Constants `METADATA`, `TEXT_NOTE`, `CONTACT_LIST`, `EVENT_DELETION`, `RELAY_LIST`; `Kind::from(n)` makes any other. `is_replaceable()`, `is_ephemeral()`, `is_addressable()`. |
| `Timestamp` | Whole seconds since the Unix epoch. `from_secs`, `as_secs`, `now`. |
| `Tag`, `Tags` | A `Tag` is a non-empty array of strings whose first element is the name. Constructors such as `Tag::event`, `Tag::public_key`, `Tag::identifier`, `Tag::coordinate`, `Tag::expiration`, `Tag::hashtag` (lowercases) and `Tag::custom`. `Tag::kind()` is the name and `Tag::content()` the first value; `as_slice()` gives every element. `Tags` reads `identifier()`, `expiration()`, `public_keys()`, `event_ids()`, `coordinates()` and `hashtags()`. |
| `SingleLetterTag` | One ASCII letter: the tag names a filter can select on. |
| `Coordinate` | `kind:pubkey:identifier`. |
| `RelayUrl` | A `ws` or `wss` URL. Parsing normalizes it (scheme and host lowercased, default port dropped), so equal relays compare, order and hash equal. `wss://a` equals `wss://a/`; display keeps a trailing slash only if the input had one. |

Public keys in tags, `Tags::public_keys` and `FromStr` are hex only. Human-facing Nostr encodings
belong to [`fava-nip19`](../fava-nip19/README.md).

Parsing fails with `ParseError`, which carries a fixed message.

## Filters

`Filter` is one NIP-01 subscription filter: `ids`, `authors`, `kinds`, `since`, `until`, `limit`
and single-letter tag sets in `generic_tags`. It is built with chained methods and serializes to
the NIP-01 JSON a relay expects.

```rust
# use fava_primitives::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let author = PublicKey::from_hex(
#     "79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798",
# )?;
let filter = Filter::new()
    .kind(Kind::TEXT_NOTE)
    .author(author)
    .hashtag("nostr")
    .since(Timestamp::from_secs(1_700_000_000))
    .limit(50);

let json = serde_json::to_string(&filter)?;
// {"authors":["79be…"],"kinds":[1],"since":1700000000,"limit":50,"#t":["nostr"]}
# assert!(json.contains(r##""#t":["nostr"]"##));
# Ok(())
# }
```

The builder also has `id`, `ids`, `authors`, `kinds`, `event`, `events`, `pubkey`, `pubkeys`,
`hashtags`, `identifier`, `coordinate`, `coordinates`, `until`, `custom_tag` and `custom_tags`.

### Matching

`matches_filter(&event, &filter)` reports whether an event satisfies a filter's `ids`, `authors`,
`kinds`, `since`, `until` and tag sets. `limit` is ignored; applying it belongs to whoever
collects the matches. An absent field and an empty collection are both unconstrained, except that
a tag entry with no values matches nothing.

```rust
# use fava_primitives::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let author = PublicKey::from_hex(
#     "79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798",
# )?;
# let event: Event = serde_json::from_value(serde_json::json!({"id": "00".repeat(32), "pubkey": author, "created_at": 1, "kind": 1, "tags": [], "content": "hello", "sig": null}))?;
assert!(matches_filter(&event, &Filter::new().kind(Kind::TEXT_NOTE).author(author)));
assert!(!matches_filter(&event, &Filter::new().kind(Kind::METADATA)));
# Ok(())
# }
```

To match one event against many filters, build a `PreparedEvent` once. Its `matches(&filter)`
follows the same rules as `matches_filter`.

```rust
# use fava_primitives::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let author = PublicKey::from_hex(
#     "79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798",
# )?;
# let event: Event = serde_json::from_value(serde_json::json!({"id": "00".repeat(32), "pubkey": author, "created_at": 1, "kind": 1, "tags": [["t", "nostr"]], "content": "hello", "sig": null}))?;
# let filters = vec![Filter::new().hashtag("nostr"), Filter::new().kind(Kind::METADATA)];
let prepared = PreparedEvent::new(&event);
let matching: Vec<&Filter> = filters.iter().filter(|f| prepared.matches(f)).collect();
# assert_eq!(matching.len(), 1);
# Ok(())
# }
```

`prepared.tag_values()` yields the event's distinct single-letter tag names with their first
values. A caller that indexes filters by tag constraint looks those pairs up to choose candidates,
still tests filters with no tag constraint, and confirms each candidate with `matches`.
