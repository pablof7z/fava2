# fava-primitives

Nostr's values and the pure rules over them. Every fava2 crate imports an event, a filter and its
matching from here, so one type travels from a relay through the store to the app.

`fava-primitives` does no I/O, holds no policy, and has no secret key or signing code. It depends
on no fava crate. The design is in `docs/specs/primitives.md`.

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
use fava_primitives::EventBuilder;
use nostr::prelude::{Kind, PublicKey, Timestamp};

let author = PublicKey::from_hex(
    "79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798",
)
.unwrap();
let event = EventBuilder::new(Kind::Metadata, "{}")
    .created_at(Timestamp::from_secs(1_700_000_000))
    .finalize(author);

assert!(event.coordinate().is_some()); // Kind::Metadata is replaceable
assert_eq!(event.id, event.compute_id());
assert_eq!(event.sig, None);
```

`verify()` checks that `id` is the hash of the fields and that `sig` is the author's BIP-340
signature over it. An unsigned event fails with `VerifyError::Unsigned`.

## Filter matching

`matches_filter(event: &Event, filter: &Filter) -> bool` reports whether `event` matches one NIP-01
filter's `ids`, `authors`, `kinds`, `since`, `until` and single-letter tag sets
(`filter.generic_tags`). It reads no other field: `limit` and the NIP-50 `search` string are
ignored; the event cache applies `limit` after matching. `ids`, `authors` and `kinds` each treat an
absent field and an explicitly empty collection the same way, as unconstrained. A generic-tag entry
with an empty value list is never satisfied.

For repeated matching, `PreparedEvent::new(&event)` borrows the event and prepares its
single-letter tag values once. Its `matches(&Filter)` uses the same rules as `matches_filter`;
`tag_values()` yields distinct tag names and first values for candidate lookup.

```rust
use std::collections::BTreeSet;

use fava_primitives::{EventBuilder, PreparedEvent, matches_filter};
use nostr::prelude::{Filter, Kind, PublicKey, SingleLetterTag, Tag, Timestamp};

let author = PublicKey::from_hex(
    "79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798",
)
.unwrap();
let event = EventBuilder::new(Kind::TextNote, "note")
    .tag(Tag::hashtag("nostr"))
    .created_at(Timestamp::from_secs(500))
    .finalize(author);

let filter = Filter::new().kind(Kind::TextNote).author(author);
assert!(matches_filter(&event, &filter));
assert!(!matches_filter(&event, &Filter::new().kind(Kind::Metadata)));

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
