# Swift showcase scroll test, iPhone

Status 2026-11-06: not run. The device gate of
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

## Run, once the phone is connected (not yet run)

```sh
cd examples/fava-showcase/ios
xcodebuild test -project Showcase.xcodeproj -scheme Showcase -configuration Release \
  -destination 'platform=iOS,id=00008150-001E118E3CD2401C' \
  DEVELOPMENT_TEAM=456SHKPP26 CODE_SIGNING_ALLOWED=YES -allowProvisioningUpdates \
  -only-testing:ShowcaseUITests/ScrollUITests
```

`-allowProvisioningUpdates` lets Xcode create the profiles for `fava2.showcase` and
`fava2.showcase.uitests` on first use; if the team does not allow those bundle ids, the build
says so. `ScrollUITests` records the hitch ratio itself (`XCTHitchMetric`, first run only; read it
from the `.xcresult`). The signposts need the device's log: `log collect --device` after the run,
then `log show --signpost --style ndjson` on the archive into `measure/signposts.py` (unverified).

## Simulator hitches

- `xcrun xctrace record --template 'Animation Hitches' --device <iPhone 17 Pro simulator>
  --all-processes` fails at once: "Hitches is not supported on this platform."
- `XCTHitchMetric` records no value in the simulator (simulator doc).

So the simulator gives no hitch ratio by either route. The hitch ratio against the 5 ms/s mark
exists only on the phone.

## Pass marks to fill in

| mark | value on the iPhone |
|---|---|
| scroll hitch time ratio under 5 ms/s | not measured |
| `FeedRows.apply` p95 under 2 ms | not measured |
| `Observed.init` p95 under 1 ms | not measured |
| 3,000 rows reached, both runs | not measured |
