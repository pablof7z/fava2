# NIP-29 iPhone proof

The run uses the `fava-groups` SwiftUI example, the generated Swift package, an iPhone 17 Pro
simulator running iOS 26.5, and a dedicated Croissant relay on `kind2`. The relay endpoint is
`wss://nip29.f7z.io/fava-proof`. Group `iphone-proof-20261124-v2` allows public reads and open joins
and restricts kind-9 posts to members. The iPhone test account and independent `nak` writer use
different disposable identities.

## Build and relay checks

| Check | Result |
| --- | --- |
| `fava-simple-groups` with and without `--//:uniffi` | 22 unit tests and 13 BDD scenarios (52 steps) passed in each mode. The enabled targets passed again on `master` with cached test results disabled. |
| Consumer package generation | `fava-cli swift` generated `FavaFFI.xcframework` with `ios-arm64` and `ios-arm64-simulator` slices. XcodeGen generated the app project. |
| Standalone simulator launch | XcodeBuildMCP built, installed, and launched `fava2.groups`. The running app showed relay metadata and the message previously seeded by `nak`. The final standalone launch reopened the saved group with no launch arguments or injected key and showed the three final-run posts. |
| Test relay | Dedicated Croissant service active on loopback port 3339. NIP-11 reported a distinct relay identity. `nak` verified the public metadata, member list, and seeded kind-9 message. |
| Existing relay | Root NIP-11 identity and WebSocket checks passed before and after the Caddy reload. |
| Independent `nak` enforcement check | Member kind-9 write accepted and fetched through a separate connection. Outsider kind-9 write refused with `blocked: unknown member`. |

The [relay fixture](../../examples/fava-groups/relay/README.md) documents the service, Caddy
route, and group settings. The [example README](../../examples/fava-groups/README.md) documents
the app and repeatable simulator harness.

## Simulator results

The final run passed all four tests with zero failures and zero skips. XcodeBuildMCP reported
82.439 s for the suite. The previous run also passed all four tests in 80.589 s. The final run
followed a visual pass that removed duplicate acceptance text from the publication sheet.

| Test | Observed result | Time |
| --- | --- | ---: |
| Connection validation | Open stayed disabled until both fields were filled. An invalid relay URL showed an error without leaving the form. | 8.872 s |
| Dark Mode and accessibility text | The relay’s group title and the seeded message appeared. The compose control remained hittable. The test captured the rendered state. | 5.091 s |
| Nonmember, join, and post | Croissant refused a new account’s kind-9 post with `blocked: unknown member`, accepted its open join request, then accepted its new post. The app displayed each outcome. `nak` fetched the post made after joining and confirmed the refused post was absent. | 28.911 s |
| Live round trip and relaunch | The seeded post appeared. The Post control rejected blank input. The relay accepted an iPhone post and an independent `nak` process received it. That process then signed and published a reply. The running app showed the reply and retained its account and feed after relaunch. | 32.328 s |

### Wire evidence

The app and `nak` sent kind 9 with `h` set to `iphone-proof-20261124-v2`. A separate read by both
exact event IDs returned both events with different signing public keys.

| Event | ID |
| --- | --- |
| Initial `nak` seed | `3e2da8f32b7dc6255f587cd23487377d27d473807a1144ddc040cc33e4630ddc` |
| iPhone to `nak` | `f0ecc8bef186c8c5acd999af6700129057a9ab72b893fc4a6a4f0e7f20cd395f` |
| `nak` to the open iPhone feed | `e54dbdef02b7a26671f23247777fd34f3754f69a2ff85edb2e5445dee1ce41e9` |
| iPhone post after joining | `0c9699d186fdf11e74ab15990cd140073fc20ab789e8453b4a8a61b34216e730` |

### Artifacts

- [Passing Xcode result bundle](/Users/pablofernandez/Library/Developer/XcodeBuildMCP/workspaces/fava2-nip29-iphone-proof-4feb5ece7be8/result-bundles/test_sim_2026-11-24T11-13-25-418Z_pid13934_4bfc30d7.xcresult)
- [Independent wire evidence and test summary](/Users/pablofernandez/Library/Developer/XcodeBuildMCP/workspaces/ios-281473dd5ede/nip29-proof-evidence/run-3)
- [Live round trip screenshot](/Users/pablofernandez/Library/Developer/XcodeBuildMCP/workspaces/ios-281473dd5ede/nip29-proof-evidence/run-3/live-roundtrip.png)
- [Dark Mode and larger text screenshot](/Users/pablofernandez/Library/Developer/XcodeBuildMCP/workspaces/ios-281473dd5ede/nip29-proof-evidence/run-3/dark-accessibility.png)
- [Standalone app after the final launch](/Users/pablofernandez/Library/Developer/XcodeBuildMCP/workspaces/ios-281473dd5ede/nip29-proof-evidence/run-3/standalone-light.jpg)

## Debugging

- A Bazel attempt began while app workspace membership was being edited. The repeated run after
  the manifests settled passed.
- The initial simulator suite had two passes and two failures. Connection validation and the
  outsider refusal, join, and member post passed. The existing member fixture files contained hex
  keys despite their filenames. The app test input expects `nsec`. The harness setup was corrected
  to encode the hex keys before launching tests that use the member identity.
- The first relay fixture allowed kind 9 but omitted a management kind needed by the setup. The
  v2 fixture declares the chat and management kinds used in the run. Croissant also logs that
  its debug listener cannot bind to port 3337, already held by the root relay. NIP-11 and all
  WebSocket checks above used the working listener on port 3339.
- Xcode reported a priority-inversion warning in each of the three tests that opened a group.
  The tests passed. Their timings are functional test durations.

## Scope

The app was run on the simulator. The package includes a device slice. This run verifies public
reads, member-only writes, and open joins on Croissant. Authenticated private reads require
NIP-42, which the current `fava-relay` does not handle. The run did not exercise private reads,
invite-only joining, moderation, or device performance.
