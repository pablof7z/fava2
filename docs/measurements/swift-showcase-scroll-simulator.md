# Swift showcase scroll test, simulator

Not the device gate of [Swift bindings](../specs/swift-bindings.md) (Verification): the iPhone run
is still owed. Simulator numbers run on the Mac's CPU.

- Date: 2026-11-06. Device: iPhone 17 Pro simulator, iOS 26.5, on an Apple-silicon Mac.
- Build: `examples/fava-showcase`, Release configuration (Swift) and the Rust library built with
  `fava-cli swift` (release). Real relays: `purplepag.es`, `relay.primal.net`, `relay.damus.io`,
  `nos.lol`. Home is the follows feed of the seed npub.
- Method: `ScrollUITests`, signposts captured with `log stream` and read with
  `examples/fava-showcase/measure/signposts.py` (README of the showcase).

## What the run did

| run | rows when paging stopped | paging | swipes | open REQs at rest, before | after, back at top |
|---|---|---|---|---|---|
| empty cache | 1,926 | 215 s | 50 up and 50 down | 92 | 102 |
| relaunch, cache full | 613 | 295 s | 50 up and 50 down | 50 | 54 |

The target was 3,000 rows. Paging stopped short in both runs: the list did not grow for two
minutes of swiping to its end (earlier runs of the same test stopped at 1,983, 2,108 and 2,313
rows from an empty cache, and at 620 from a full one). The swipes ran at the rows loaded. A
relaunch with the cache full loaded 613 rows where an empty cache loaded 1,926.

Cause (found 2026-11-06, reproduced in Rust against the same relays and routers): the app stops
calling `load_older`, because the last row stops changing. Each relay pages from its own cursor
(fava-feed A4). A relay that holds few of the follows' notes answers a page of 100 that reaches
years back, and its oldest note becomes the last row; every later page of the busy relays lands
above it. Home asks for a page only when the last row appears, and that row is already on screen,
so no further call comes. Measured with a Rust feed of the same filter: calling `load_older(100)`
only when the last row changes stopped at 5,182 rows after 8 calls from an empty cache (last row
2023-06-18), and at 4,320 rows after 6 calls with the cache full (last row 2023-01-03), while
4,230 of those 4,320 rows were older than the cursor of a relay still `Ready` an hour back.
Calling it every 3 s instead reached 64,150 rows in 184 s. No relay was `Unpaged`: with `limit`
set, the outbox and fallback routers send every relay the same whole filter, which
`add_filters` keeps as one.

## Main-actor intervals during the swipes (ms)

| run | interval | count | p50 | p95 | max | mark |
|---|---|---|---|---|---|---|
| empty cache | `FeedRows.apply` | 6 | 0.135 | 0.437 | 0.437 | p95 under 2 |
| empty cache | `Observed.init` | 603 | 0.049 | 0.095 | 0.168 | p95 under 1 |
| empty cache | `Observed.reread` | 2,924 | 0.030 | 0.227 | 0.649 | |
| full cache | `FeedRows.apply` | 3 | 0.132 | 0.146 | 0.146 | p95 under 2 |
| full cache | `Observed.init` | 267 | 0.036 | 0.075 | 0.121 | p95 under 1 |
| full cache | `Observed.reread` | 1,108 | 0.024 | 0.199 | 0.395 | |

- `FeedRows.apply` during the swipes had few samples (6 and 3 batches, each k = 1): few new notes
  arrived while swiping. During paging, batches were up to k = 58, and the p95 over the paging
  window was at most 0.47 ms. `FeedRows.apply` calls nothing in Rust.
- `Observed.init` per `row appeared` event: 603 / 1,125 = 0.54 (empty cache), 267 / 479 = 0.56
  (full cache). Never more than one per appearance during the swipes: `List` reuses cells.
  Over the paging windows the ratio was 1.14 to 1.23, which is a profile subscription started
  for each author name that appears, plus the few `Live` values of the tabs.
- Hitch time ratio: not measured. `XCTHitchMetric` on the simulator recorded no metrics
  (`hasPerformanceMetrics: false` in the result bundle). Owed on the iPhone.

## Open REQs

The count at rest on Home (before any swiping) was 92 and 50; back at the top after the run it was
102 and 54. They did not return to what they were: 10 and 4 REQs stayed open, the older pages the
feed holds. The test only reports the numbers.

Leaving a profile does close its REQs: `testLeavingAProfileClosesItsRequests` reads the open REQs
from the Relays tab, opens a profile (the count rises), goes back, and the count returns to what it
was.
