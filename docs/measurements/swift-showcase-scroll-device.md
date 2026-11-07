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

### To finish the gate

1. Connect the phone by cable, keep it unlocked, and run the command above with `log collect
   --device-udid ... --output run.logarchive` right after, then `log show --archive run.logarchive
   --signpost --style ndjson --predicate 'subsystem BEGINSWITH "fava2"' | python3 -I
   examples/fava-showcase/measure/signposts.py /dev/stdin` (unverified).
2. Make the fling not tap on a device (start the press at a point that is not on a row, or use
   `swipeUp` with velocity) and apply the hitch metric to the Home run. This is a harness change
   still owed; not done here.

## Simulator hitches

- `xcrun xctrace record --template 'Animation Hitches' --device <iPhone 17 Pro simulator>
  --all-processes` fails at once: "Hitches is not supported on this platform."
- `XCTHitchMetric` records no value in the simulator (simulator doc).

So the simulator gives no hitch ratio by either route. The hitch ratio against the 5 ms/s mark
exists only on the phone.

