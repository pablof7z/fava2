# fava-primitives

Nostr's values and the pure rules over them. Every fava2 crate imports an event, its id, key,
signature, kind, tags, timestamp, relay URL, filter and the filter matching from here, so one type
travels from a relay through the store to the app and nothing converts between representations. No
crate depends on the external `nostr` crate.

`fava-primitives` does no I/O, holds no policy, and has no secret key or signing code. It depends
on no fava crate. The design is in `docs/specs/primitives.md`.

## Values

| Type | What it is |
| --- | --- |
| `EventId`, `PublicKey`, `Signature` | 32, 32 and 64 bytes. Written and parsed as hex (either case in, lowercase out). |
| `Kind` | A `u16`. Named constants `METADATA`, `TEXT_NOTE`, `CONTACT_LIST`, `EVENT_DELETION`, `RELAY_LIST`; `Kind::from(n)` makes any other. `is_replaceable` (0, 3, 10000 to 19999), `is_ephemeral`, `is_addressable`. |
| `Timestamp` | Whole seconds since the epoch. |
| `Tag`, `Tags` | A tag is a non-empty array of strings. `Tags` reads `identifier()`, `expiration()`, `public_keys()`, `event_ids()`, `coordinates()`, `hashtags()`. |
| `SingleLetterTag` | One ASCII letter, the only tag name a filter selects on. |
| `Coordinate` | `kind:pubkey:identifier`. The identifier is everything after the second colon. |
| `RelayUrl` | A `ws` or `wss` URL. `wss://a` equals `wss://a/` and shows the spelling it was parsed from. |
| `Filter` | One NIP-01 filter. It is written to relays, never read back, and has no `search` field. |

`PublicKey` parses from hex only, in tags and in `FromStr`. An app that shows or accepts `npub` and
`nsec` text uses `PublicKey::to_npub`, `PublicKey::from_npub`, `encode_nsec` and `decode_nsec`.

## Event

`Event` is one Nostr event: `id`, `pubkey`, `created_at`, `kind`, `tags`, `content`, and
`sig: Option<Signature>`. The signature is absent while a locally created event is still waiting
to be signed; everything else is already fixed. `coordinate()` returns the replaceable or
addressable `Coordinate` the event belongs to (`None` for an ordinary event). `Event` implements
`Serialize` and `Deserialize` as the NIP-01 event object.

`EventBuilder::new(kind, content)` takes `.tag(..)`, `.tags(..)` and `.created_at(..)`.
`.finalize(pubkey)` sets the author and computes the id; the result has no signature. A signer
adds it ([fava-accounts](../fava-accounts/README.md)); the builder never signs.

```rust
use fava_primitives::{EventBuilder, Kind, PublicKey, Timestamp};

let author = PublicKey::from_hex(
    "79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798",
)
.unwrap();
let event = EventBuilder::new(Kind::METADATA, "{}")
    .created_at(Timestamp::from_secs(1_700_000_000))
    .finalize(author);

assert!(event.coordinate().is_some()); // Kind::METADATA is replaceable
assert_eq!(event.id, event.compute_id());
assert_eq!(event.sig, None);
```

The id is SHA-256 over `[0, pubkey, created_at, kind, tags, content]` written with `serde_json`.
`verify()` checks that `id` is the hash of the fields and that `sig` is the author's BIP-340
signature over it. An unsigned event fails with `VerifyError::Unsigned`.

## Filter matching

`matches_filter(event: &Event, filter: &Filter) -> bool` reports whether `event` matches one NIP-01
filter's `ids`, `authors`, `kinds`, `since`, `until` and single-letter tag sets
(`filter.generic_tags`). It reads no other field: `limit` is ignored; the event cache applies
`limit` after matching. `ids`, `authors` and `kinds` each treat an absent field and an explicitly
empty collection the same way, as unconstrained. A generic-tag entry with an empty value list is
never satisfied.

For repeated matching, `PreparedEvent::new(&event)` borrows the event and prepares its
single-letter tag values once. Its `matches(&Filter)` uses the same rules as `matches_filter`;
`tag_values()` yields distinct tag names and first values for candidate lookup.

```rust
use std::collections::BTreeSet;

use fava_primitives::{
    EventBuilder, Filter, Kind, PreparedEvent, PublicKey, SingleLetterTag, Tag, Timestamp,
    matches_filter,
};

let author = PublicKey::from_hex(
    "79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798",
)
.unwrap();
let event = EventBuilder::new(Kind::TEXT_NOTE, "note")
    .tag(Tag::hashtag("nostr"))
    .created_at(Timestamp::from_secs(500))
    .finalize(author);

let filter = Filter::new().kind(Kind::TEXT_NOTE).author(author);
assert!(matches_filter(&event, &filter));
assert!(!matches_filter(&event, &Filter::new().kind(Kind::METADATA)));

let mut unconstrained = Filter::new();
unconstrained.ids = Some(BTreeSet::new());
assert!(matches_filter(&event, &unconstrained));

let impossible = Filter::new().custom_tags(SingleLetterTag::LOWERCASE_T, Vec::<String>::new());
assert!(!matches_filter(&event, &impossible));

let prepared = PreparedEvent::new(&event);
assert!(prepared.matches(&filter));
assert!(prepared.tag_values().any(|(letter, value)| {
    letter == SingleLetterTag::LOWERCASE_T && value == "nostr"
}));
```
