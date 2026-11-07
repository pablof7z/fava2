# Swift showcase scroll test, iPhone

Status 2026-11-07: run once on the phone; only partly measured (below). The device gate of
[Swift bindings](../specs/swift-bindings.md) (Verification) is still owed, and the simulator
numbers in [swift-showcase-scroll-simulator.md](swift-showcase-scroll-simulator.md) are not a
pass.

## What blocks it

Pablo's iPhone (iPhone18,2, iOS 27.2, UDID `00008150-001E118E3CD2401C`) is paired and
`xcrun devicectl list devices` shows it `unavailable`; `xcrun xctrace list devices` lists it under
"Devices Offline". It has to be unlocked and connected (cable, or Wi-Fi debugging switched on)
before any run.

## What is ready

- The Release app and its UI tests build and sign for a device from this repository:
  `xcodebuild build-for-testing -project Showcase.xcodeproj -scheme Showcase -configuration Release
  -destination 'generic/platform=iOS' DEVELOPMENT_TEAM=456SHKPP26 CODE_SIGNING_ALLOWED=YES
  CODE_SIGN_STYLE=Automatic` gave `TEST BUILD SUCCEEDED` (the team is "SANITY ISLAND LLC", the
  paid team already in Xcode on this Mac). `project.yml` sets `CODE_SIGNING_ALLOWED: NO` and an
  empty team for the simulator, so the device run passes those two settings on the command line.
- The device libraries are in the XCFramework `fava-cli swift` writes.

## Run 2026-11-07 (iPhone 17 Pro Max, iOS 27.2, Release)

Commands, from `examples/fava-showcase/ios` of a worktree off `master` (e2c55398):

```sh
tools/bazelw run //crates/fava-cli:fava-cli -- swift "$PWD/examples/fava-showcase/crates/fava-showcase-native" --out "$PWD/examples/fava-showcase/ios/build"
xcodegen generate
xcodebuild test -project Showcase.xcodeproj -scheme Showcase -configuration Release \
  -destination 'platform=iOS,id=00008150-001E118E3CD2401C' \
  DEVELOPMENT_TEAM=456SHKPP26 CODE_SIGNING_ALLOWED=YES -allowProvisioningUpdates \
  -resultBundlePath device.xcresult -only-testing:ShowcaseUITests/ScrollUITests
xcrun xcresulttool get test-results metrics --path device.xcresult
xcrun xcresulttool export attachments --path device.xcresult --output-path att
```

Signing worked with `-allowProvisioningUpdates`. The phone was on the network (Wi-Fi), not a cable.

One harness change was needed before the app would start on the device: the tests passed
`NSTemporaryDirectory()` of the test runner as `SHOWCASE_DATA_DIRECTORY`, a path outside the app's
sandbox on a device, so the app crashed at launch in `directory`. The tests now pass a name
relative to Application Support and the app resolves it there (`ShowcaseApp.swift`,
`ShowcaseUITests.swift`). It changes no measured code path.

### Result

| run | rows when paging stopped | paging | swipes | open REQs before / after |
|---|---|---|---|---|
| empty cache | 19 (invalid, below) | 282 s | 50 up and 50 down | 85 / 109 |
| relaunch, cache full | 3,057 (3,077 after) | 793 s | 50 up and 50 down | 46 / 55 |

Whole test: 1,980 s, 1 failure (the empty-cache run short of 3,000).

The empty-cache run is not a Home scroll. Its end screenshot (`scroll-empty-cache` in the
`.xcresult`) shows a Profile screen ("19 notes"): on the phone a fling (20 ms press, then drag)
was taken as a tap on a note, the app opened that author's Profile, and the paging and the
swipes ran there. So its "19 rows" is the profile's notes, and the hitch metric (recorded in this
run only) covers a 19-note list. The full-cache run stayed on Home and reached 3,000 rows.

### Pass marks

| mark | value on the iPhone | verdict |
|---|---|---|
| scroll hitch time ratio under 5 ms/s | 0 ms/s, 0 hitches (`XCTHitchMetric`), but over a 19-note Profile list, not Home | not measured on Home; the 0 is not evidence |
| `FeedRows.apply` p95 under 2 ms | not measured | not measured |
| `Observed.init` p95 under 1 ms | not measured | not measured |
| at most 1 `Observed.init` per row appeared | not measured | not measured |
| 3,000 rows reached, both runs | empty cache: no (Profile, see above); full cache: yes (3,057) | fail for the empty-cache run as run |

No mark failed on a measurement; three were not measured and the hitch figure is on the wrong
screen.

### Why the signposts are missing

- `sudo log collect --device-udid ... --last 3m` fails: "Device not configured (6)". The phone
  is connected over the network (`idevice_id -l` lists nothing), and `log collect` needs USB. A
  cable would likely fix this; not tried.
- `xcrun xctrace record --template 'Animation Hitches' --device <udid> --launch -- fava2.showcase`
  recorded once (kperf lock error once, then a start) and otherwise stopped with "Timed out
  waiting for device to boot" while the phone was idle; no trace was saved. `--all-processes`
  gave the same timeout. Attaching to the test's app was not tried: the test launches the app
  twice.
- `XCTHitchMetric` is recorded for the first run of the test only (the empty-cache run), so with
  the tap problem above the full-cache run has no hitch figure.

## Run 2 2026-11-07: fling cannot tap, metrics in the test

Changes to `ScrollUITests`: the drag stays in the left margin of the window (x = 2%), where no row
is; every count read and the swiping check that `navigationBars["Home"]` exists (the test stops if
the app left Home); the two runs are two test methods (`test1...EmptyCache`, then
`test2...CacheFull` on the same data directory), because XCTest keeps one set of metrics per
method; each swipe block is measured with `XCTHitchMetric` and `XCTOSSignpostMetric` for
`FeedRows.apply`, `Observed.init` and `Observed.reread` (subsystem `fava2.swift`, category
`main-actor`), so the numbers are in the `.xcresult` and need no cable:

```sh
xcodebuild test ... -resultBundlePath full.xcresult -only-testing:ShowcaseUITests/ScrollUITests   # the command above
xcrun xcresulttool get test-results metrics --path full.xcresult
```

Result (phone on the network): `test1` (empty cache) passed in 1,486 s: it stayed on Home, reached
3,000 rows (the test fails below that) and measured:

| metric over the 50 up and 50 down flings | value |
|---|---|
| Hitch Time Ratio | 0 ms/s |
| Number of Hitches | 0 |
| Hitches Total Duration | 0 s |
| `Observed.init` duration (mean per interval) | 0.057 ms |
| `Observed.reread` duration (mean per interval) | 0.478 ms |
| `FeedRows.apply` | no value reported (no such interval in the window, or the metric drops it; not told apart) |

`test2` (relaunch, cache full) passed in 1,596 s (so it stayed on Home and reached 3,000 rows)
but recorded no metrics: the runner logged "connection to service named
com.apple.metricmeasurement.MetricMeasurementHelper" invalid at the end of the measure block. The
rerun that would repeat it failed to start: "Timed out while enabling automation mode" on three
launches in a row (the phone answered `devicectl` and launched the app, so it was awake). Row
counts and open REQs of both runs were not kept (the result attachment was deleted on success;
`keepAlways` is now set, so a rerun keeps it).

What `XCTOSSignpostMetric` gives: one value per interval name per measure iteration, the mean
duration of that name's intervals in the block (`Observed.init` 0.047 ms here matches the
simulator's 0.046 ms median). It has no p95, no maximum and no count, and it does not count the
`row appeared` events (an event is not an interval). So in the test:

- `FeedRows.apply` p95 under 2 ms and `Observed.init` p95 under 1 ms cannot be read. The means of
  `Observed.init` (0.057 ms) and `Observed.reread` (0.48 ms) are far below the marks, which
  suggests but does not show the p95s pass.
- At most one subscribe per row appeared cannot be read: that needs the count of `Observed.init`
  intervals against the count of appearances. A counter the app shows (as it shows open REQs) or
  `log collect` over a cable would give it; neither exists yet.

### Pass marks after run 2

| mark | iPhone | verdict |
|---|---|---|
| hitch time ratio under 5 ms/s | 0 ms/s, 0 hitches, empty-cache run on Home only | pass for that run; full-cache run not recorded |
| `FeedRows.apply` p95 under 2 ms | not measurable in-test; no mean reported | not measured |
| `Observed.init` p95 under 1 ms | mean 0.057 ms; p95 not measurable | not measured (mean far below) |
| at most 1 subscribe per row | not measurable in-test | not measured |
| 3,000 rows, both runs | both tests passed, which asserts 3,000 on Home | pass (counts not kept) |

A hitch figure of exactly 0 over 100 flings of a 3,000-row list is plausible on this phone but
unchecked against Instruments (xctrace did not run, see above).

## Simulator hitches

- `xcrun xctrace record --template 'Animation Hitches' --device <iPhone 17 Pro simulator>
  --all-processes` fails at once: "Hitches is not supported on this platform."
- `XCTHitchMetric` records no value in the simulator (simulator doc).

So the simulator gives no hitch ratio by either route. The hitch ratio against the 5 ms/s mark
exists only on the phone.

