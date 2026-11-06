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

## After the boundary change (2026-11-06)

[Feed A23](../specs/feed.md): `load_older` asks only the relays whose oldest event is the newest,
`Feed::boundary()` says where that is, and Home pages when a row at or older than it appears
(then `FeedRows.reachesBoundary`, replaced by `rows.appeared`, feed A24). The first build (a page in flight counted in the boundary) gave
1,775 rows in 904 s from an empty cache and 654 rows (stalled, 299 s) from a full one. The Rust
repro of the same filter, routers and relays, calling `load_older(100)` whenever the boundary
changed, showed why: with in-flight pages counted, a page that took 20 to 40 s held the boundary
and the loop idled for that long (1,774 rows after 300 s, 81 calls). Fixed in the same change:
an in-flight page does not hold the boundary, and one boundary is read per call.

| run (final build) | rows | paging | row appearances while paging | `load_older` calls |
|---|---|---|---|---|
| Rust repro, boundary-driven, 290 s | 130,579 | no idle over 1 s | not a UI | 772 |
| empty cache | 1,928 | 902 s (the test's 900 s cap) | 1,014 | 97 |
| relaunch, cache full | 1,546 | 902 s (the cap) | 1,009 | 79 |

Paging no longer stalls; both runs ended at the test's 900 s cap while the list still grew (the
earlier build stopped on the 120 s no-growth rule at 215 s and 295 s). The list holds about 900
rows more than the viewer has reached (1,928 loaded, 1,014 appearances), so the feed is ahead of
the swipes: they cover about 1.1 rows per second, and 3,000 rows needs about 2,700 s at that
rate. The target is out of reach of a 900 s cap, not of the feed. Rows per `load_older` call are
about 20 in the app against about 170 in the Rust loop, because the app calls only when the viewer
reaches the boundary; the loop calls whenever it moves.

## After faster swipes and `rowAppeared` (2026-11-06, final fixes): 3,000 rows reached

The test swiped by `swipeUp(velocity: .fast)` on the list element, which resolves the element
(a snapshot of a list with thousands of rows) and moves a few rows per gesture. A rerun of that
test (Release, iPhone 17 Pro simulator, same relays) still stopped at 1,952 rows (empty cache,
902 s cap) and 1,685 (full cache, 917 s), with 1,176 row appearances in the first paging window:
about 1.3 appearances per second. The feed was not the limit.

Now each fling is a 20 ms press and a drag between two points of the window at 4,000 pt/s, the
row count is read every 10 flings, and the app reports each appearing row with
`rows.appeared(row, pageSize: 100)` (the feed compares it with its boundary, feed A24).

| run | rows when paging stopped | paging | appearances while paging | swipes |
|---|---|---|---|---|
| empty cache | 3,084 (3,106 after the swipes) | 588 s | 2,224 | 50 up and 50 down |
| relaunch, cache full | 3,094 (3,134 after) | 672 s | 2,568 | 50 up and 50 down |

Both runs passed the 3,000-row target inside the 900 s cap (the result is simulator, Mac CPU; the
iPhone gate is still owed). The pace is about 3.8 appearances per second, three times the earlier
swipes. Open REQs at rest, before and after the swipes: 86 and 99 (empty cache), 47 and 56 (full).

## Main-actor intervals (ms), final run

| run | window | interval | count | p50 | p95 | max | mark |
|---|---|---|---|---|---|---|---|
| empty cache | swiping | `FeedRows.apply` | 8 | 0.149 | 0.562 | 0.562 | p95 under 2 |
| empty cache | swiping | `Observed.init` | 3,822 | 0.046 | 0.071 | 0.202 | p95 under 1 |
| empty cache | swiping | `Observed.reread` | 19,869 | 0.030 | 0.191 | 0.805 | |
| empty cache | paging | `FeedRows.apply` | 676 | 0.083 | 0.192 | 0.447 | p95 under 2 |
| full cache | swiping | `FeedRows.apply` | 30 | 0.134 | 0.326 | 0.545 | p95 under 2 |
| full cache | swiping | `Observed.init` | 1,792 | 0.046 | 0.069 | 0.159 | p95 under 1 |
| full cache | swiping | `Observed.reread` | 9,632 | 0.029 | 0.187 | 0.611 | |
| full cache | paging | `FeedRows.apply` | 642 | 0.079 | 0.170 | 0.398 | p95 under 2 |

`Observed.init` per row appeared: 1.03 and 1.08 during the swipes, 1.07 and 1.04 while paging.
The largest `FeedRows.apply` batch was k = 66 (0.17 ms p95 per changed row). The hitch ratio is
still not measured (the simulator records none).

The sections below are from the earlier, slower swipes.

## Main-actor intervals during the swipes (ms), earlier run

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
102 and 54. That run did not log which REQs they were; the earlier reading here, "the older pages
the feed holds", was a guess and is wrong (below).

A second run (2026-11-06, same test) wrote every relay's `Relay::subscriptions()` (relay, filter,
holders, state) to a file every 2 s, 744 readings, with a temporary dump that is not committed. It
read 97 before and 100 after from an empty cache (2,034 rows), 46 and 54 from a full one (602
rows).

| reading | feed heads (kind 1) | follow lists (kind 3) | relay lists (kind 10002) | pages | profiles (kind 0) | authors held |
|---|---|---|---|---|---|---|
| empty cache, before | 74 | 4 | 4 | 0 | 15 | 7 |
| empty cache, after | 74 | 4 | 4 | 0 | 18 | 9 |
| full cache, before | 36 | 2 | 2 | 0 | 6 | 3 |
| full cache, after | 36 | 2 | 2 | 0 | 14 | 8 |

- The feed heads are one REQ per relay the outbox router picks for the 893 follows, the same before
  and after: from an empty cache 41 answered, 25 waiting on relays that never connected (`.onion`
  addresses, `127.0.0.1`, `nostr.wine` and others still retrying) and 8 the relay closed
  (`auth-required`, "kind not allowed", "too many authors"). Each is what the feed needs.
- No page stayed open: page REQs (`until`, `limit: 101`) appear only in the readings of the first
  10 s after launch and close at their `EOSE` (fava-feed A7). None was open at either reading.
- No REQ ever had 0 holders: none waited for its `CLOSE`.
- What changes is the kind 0 REQs: one per author name `@Live` holds, on each relay routing picks
  for that author (1 to 4). The rows at the top after the run are other notes, by other authors,
  than at launch: new notes kept arriving during the 10 to 25 minutes of the run.
- `List` keeps a few rows' state past the screen. A short run of the same app (swipe 15 times up
  and down, then back to the top), counting the `@Live` values held and the author names on
  screen (`onAppear` minus `onDisappear`), read 6 names on screen and 10 row values held at rest,
  12 to 17 while swiping, and 10 again back at the top. So about 4 rows off screen keep their
  profile subscription; the number does not grow with swiping. That is SwiftUI's, not fava's: the
  values are released when `List` releases the rows.

Leaving a profile does close its REQs: `testLeavingAProfileClosesItsRequests` reads the open REQs
from the Relays tab, opens a profile (the count rises), goes back, and the count returns to what it
was.
