# Opening a group showed a wait in passing simulator tests

Xcode reported a priority-inversion warning in the three passing tests that opened a group. That
warning means work scheduled with higher priority had to wait for work scheduled with lower
priority. The example opens storage and builds the library before showing the group. In that
construction path, `Fava::new` waits for restored events before continuing. This identifies one
wait worth measuring. The existing report does not establish which wait caused the warning or how
much a person would notice on a phone.
[Recorded warning](../../docs/measurements/nip29-iphone-proof.md#L65)
[The app's opening action](../../examples/fava-groups/ios/Sources/FavaGroupsApp.swift#L62)
[Storage and library setup](../../examples/fava-groups/ios/Sources/FavaGroupsApp.swift#L88)
[Startup waits for event restoration](../../crates/fava/src/lib.rs#L178)

**Advice.** Capture the wait during a group open before changing the app or library. If library
construction owns the blocking dependency, give ordinary app callers a sound way to wait for
readiness without tying up the screen. This follows principles III and IV. The test passes still
establish the interactions they checked.
