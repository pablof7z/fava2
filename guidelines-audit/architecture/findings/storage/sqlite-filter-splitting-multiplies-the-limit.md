# A large SQLite filter can exceed its own limit

**Reproduced through `StoreBackend::read`.** The contract gives each filter one limit. When SQLite
cannot fit a filter's values in a single statement, the adapter splits the alternatives. Every
part keeps the full limit. The adapter combines the results without applying the original limit
to the combined set. A filter asking for one event can therefore return more than one.
[Read contract](../../../../crates/fava-event-store/src/lib.rs#L26-L31) ·
[Split and combine](../../../../crates/event-store/sqlite/src/records.rs#L54-L100) ·
[Limit in each statement](../../../../crates/event-store/sqlite/src/records.rs#L171-L218)

The scratch program linked the normal Bazel targets at `c64ee034` and used only local test data.
It opened `SqliteStoreBackend::open(":memory:")`, then wrote two ordinary local event records
with IDs made from the big-endian `u32` values `1` and `60_000` followed by 28 zero bytes.
Each event's timestamp was its numeric ID prefix. It read the same two stored matches twice.

| One filter with `limit(1)` | Rows returned |
| --- | ---: |
| Exactly those two IDs | 1 |
| All similarly constructed IDs for `0..65_536` | 2 |

The logical `EventCache::query` still applies its final per-filter limit. The reproduced failure
is in the backend contract. The two layers can also exercise different candidate sets, since the
logical cache rejects obsolete, expired, and wrong-relay records after fetching them. The existing
split test checks that splitting keeps the other conditions, but sends no limit.
[Logical limit](../../../../crates/fava-event-store/src/lib.rs#L429-L466) ·
[Current split test](../../../../crates/event-store/sqlite/src/records.rs#L801-L847)

**Keep or cut.** Keep the variable-limit workaround inside fava-event-store-sqlite. Make its split
branch apply the limit once to the original filter's candidates, using the same ordering as its
unsplit branch. Keep the existing test of the other filter conditions and add a limited case that
has a match in more than one part.
