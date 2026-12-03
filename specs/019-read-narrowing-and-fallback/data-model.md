# Data Model: `#p`-Only Read Handoff and Limited-Filter Narrowing

No new structs, enums, or trait methods are introduced. `fava-routing`'s `Destination { relay, filters, covers }` layout is unchanged.

## `fava-router-outbox`

### `OutboxWork::routes` & `narrow` (`crates/routers/outbox/src/lib.rs`)

| Rule | Behavior |
|---|---|
| `Destination.covers` on `RouteRequest::Read` | `served.clone()` for both `Basis::Authors` and `Basis::Tagged` (`#p`-only) |
| `narrow(filter, basis, served)` | Always narrows `authors` (for `Basis::Authors`) or `SingleLetterTag::LOWERCASE_P` (for `Basis::Tagged`) to `served`, preserving `filter.limit` whether `Some(_)` or `None` |

## `fava-router-fallback`

### Read-Filter Classification in `FallbackWork::routes` (`crates/routers/fallback/src/lib.rs`)

1. `filter.authors` is `Some(authors)`:
   - `remaining = authors.difference(&covered)`.
   - If non-empty: set `narrowed.authors = Some(remaining.clone())` (preserving `filter.limit`), emit `covers: remaining`.
2. `filter.authors` is `None` and `SingleLetterTag::LOWERCASE_P` parses to a non-empty `BTreeSet<PublicKey>`:
   - `remaining = tagged.difference(&covered)`.
   - If non-empty: set `narrowed.generic_tags[LOWERCASE_P] = remaining` hex strings (preserving `filter.limit`), emit `covers: remaining`.
3. Otherwise (no `authors` and no valid `#p` pubkeys):
   - Emit whole `filter` with `covers: BTreeSet::new()` only if `!earlier.iter().any(|d| d.filters.contains(filter))`.
