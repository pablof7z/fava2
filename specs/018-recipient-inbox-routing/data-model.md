# Data Model: Publication Recipient Inbox Routing

No new types or traits are introduced. `fava-routing`'s public router contract (`Router`, `RouterWork`, `RouteRequest`, `Destination`, `RouterObservation`, `RouteState`) is unchanged.

## `fava-routing`

### `recipients` (`crates/fava-routing/src/lib.rs`)

Behavioral contract of `pub fn recipients(event: &Event) -> BTreeSet<PublicKey>` (`docs/specs/routing.md` A36–A38):

| Field / Rule | Constraint |
|---|---|
| `Event.kind` excluded kinds | `KIND_CONTACT_LIST` (`3`) and `10_000..=19_999` always return an empty `BTreeSet` regardless of tag count |
| `Event.tags` matching names | Lowercase `"p"` on all non-excluded kinds; uppercase `"P"` additionally when and only when `Event.kind == KIND_COMMENT` (`1111`) |
| `Event.tags` value parsing | Second element (`values.get(1)`) parsed via `PublicKey::from_hex`; missing or malformed values are ignored and do not count toward the limit |
| `MAX_INBOX_RECIPIENTS` | `4` (`usize`): deduplicated valid recipient set with `len() <= 4` (`< 5`) is returned; `len() > 4` (`>= 5`) returns an empty `BTreeSet` |

### Decision Table

| Condition | Result |
|---|---|
| `event.kind == KIND_CONTACT_LIST` (`3`) or `10_000..=19_999` | Empty `BTreeSet` |
| `event.kind == KIND_COMMENT` (`1111`), distinct valid `"p"` ∪ `"P"` count `<= 4` | Combined `BTreeSet<PublicKey>` |
| `event.kind == KIND_COMMENT` (`1111`), distinct valid `"p"` ∪ `"P"` count `>= 5` | Empty `BTreeSet` |
| Any other kind, distinct valid `"p"` count `<= 4` (ignoring `"P"`) | `BTreeSet<PublicKey>` from `"p"` tags |
| Any other kind, distinct valid `"p"` count `>= 5` | Empty `BTreeSet` |
