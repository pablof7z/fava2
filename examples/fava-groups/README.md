# fava-groups

An iPhone example for reading and posting in a NIP-29 group. Enter a group ID and its relay URL
to open the feed. The group name and description come from the relay. A new account can post or
request to join, depending on the relay's rules, and the app shows the relay's answer.

`fava-simple-groups` supplies the group handle and owns routing and tags. Swift draws the feed
with `FeedRows` and reads the ordinary publication state to display relay acceptance or refusal.

## Build and run

Use macOS with Xcode, an iPhone simulator, XcodeGen and XcodeBuildMCP. From the repository root:

```sh
tools/bazelw run //crates/fava-cli:fava-cli -- swift "$PWD/examples/fava-groups/crates/fava-groups-native" --out "$PWD/examples/fava-groups/ios/build"
cd examples/fava-groups/ios
xcodegen generate
xcodebuildmcp simulator build-and-run --project-path "$PWD/FavaGroups.xcodeproj" --scheme FavaGroups --simulator-name "iPhone 17 Pro"
```

The app generates a local key on first use and keeps it in its sandbox. The Connection sheet
shows the public key for relay operators who need to add that account to a group.

## Exercise the relay

Use a disposable public-read group on an enforcing NIP-29 relay. Add the iPhone account and
a separate `nak` writer, and seed a kind-9 message. Use disposable test keys only.

| Variable | Value |
| --- | --- |
| `FAVA_GROUP_RELAY` | Relay URL |
| `FAVA_GROUP_ID` | Group ID |
| `FAVA_GROUP_TITLE` | Group name published by the relay |
| `FAVA_GROUP_SEED` | Exact content of the seeded kind-9 message |
| `FAVA_GROUP_SIGNER` | iPhone test account nsec |
| `FAVA_GROUP_PUBKEY` | Corresponding public key in hex |
| `FAVA_GROUP_NAK_SIGNER` | Separate admitted `nak` writer nsec |
| `FAVA_GROUP_OUTSIDER_SIGNER` | Fresh nonmember nsec for the refusal and join case |
| `FAVA_GROUP_INVITE` | Optional invite for that join request |
| `FAVA_GROUP_MEMBERSHIP_REFUSAL` | Optional exact refusal text to look for, defaults to `blocked: unknown member` |

With those environment variables exported, run the iOS tests alongside the independent `nak`
process from the repository root:

```sh
python3 examples/fava-groups/ios/verify.py --simulator-id YOUR_SIMULATOR_ID --evidence-dir /tmp/fava-groups-proof
```

`nak` waits for the iPhone's signed kind-9 event on the relay and records it before sending a
different event back. XCUITest waits for that second event on the already-open feed and checks
the iPhone's account and feed after relaunch. The evidence directory contains both wire events
and the Xcode test result with the paths to its screenshots and logs.

For the nonmember case, the fixture must refuse kind 9 before membership and admit the
fresh identity using the join request. Use a fresh outsider on every run.
