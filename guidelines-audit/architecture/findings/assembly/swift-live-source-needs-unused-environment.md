# An already supplied Swift live source still requires a library environment

**Confirmed from source.** `@Live` can receive a closure that uses the library environment, or
receive a source the view already holds. The direct form wraps its source in a closure that
ignores the library, then still goes through an update that traps when the library environment
is absent. The direct form already has everything needed to observe its source. The fixture
and both publication screens happen to be hosted inside an environment, so these callers do
not demonstrate a crash today. This was not run on a device.
[Direct source and update](../../../../crates/fava/swift/LiveProperty.swift#L47-L77) ·
[Fixture form](../../../../fixtures/swift-fava/Tests/SwiftFavaTests/HeldLiveTests.swift#L47-L62) ·
[Group publication view](../../../../examples/fava-groups/ios/Sources/GroupScreen.swift#L219-L239) ·
[Showcase publication view](../../../../examples/fava-showcase/ios/Sources/Tabs.swift#L215-L236)

**Keep or cut.** Let the captured-source form observe its source directly. Require environment
lookup only when resolving a source through a closure that needs the library. Keep one slot
update and the same source-identity behavior for both forms.
