import Fava
import Observation
import XCTest

/// Opens once, from any thread, and resumes whoever waits.
@MainActor
private final class Gate {
    private var opened = false
    private var waiting: CheckedContinuation<Void, Never>?

    func open() {
        opened = true
        waiting?.resume()
        waiting = nil
    }

    func wait() async {
        if opened { return }
        await withCheckedContinuation { waiting = $0 }
    }
}

/// Waits until `condition` holds, woken by the change of what it read: an `Observed`, a
/// `FeedRows`. Nothing polls; the timeout only ends a wait that nothing will satisfy.
@MainActor
func until(
    _ description: String,
    timeout: Duration = .seconds(15),
    file: StaticString = #filePath,
    line: UInt = #line,
    _ condition: @MainActor () -> Bool
) async {
    let deadline = ContinuousClock.now + timeout
    while true {
        let gate = Gate()
        var satisfied = false
        withObservationTracking {
            satisfied = condition()
        } onChange: {
            Task { @MainActor in gate.open() }
        }
        if satisfied { return }
        let timer = Task { @MainActor in
            try? await Task.sleep(until: deadline)
            gate.open()
        }
        await gate.wait()
        timer.cancel()
        if ContinuousClock.now >= deadline {
            XCTFail("timed out waiting until \(description)", file: file, line: line)
            return
        }
    }
}

/// The directory a test keeps its stores in, removed at the end of the test.
func makeDirectory() throws -> URL {
    let directory = FileManager.default.temporaryDirectory
        .appendingPathComponent("fava-swift-\(UUID().uuidString)", isDirectory: true)
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    return directory
}

/// An app's construction of `Fava`: a SQLite cache on disk, a JSON publication store, the
/// WebSocket transport and the given routers.
func appFava(in directory: URL, routers: [PreparedRouter]) throws -> Fava {
    // The three arguments are told apart by their types: publication store, event cache, pool.
    try FavaBuilder(
        jsonPublicationStore(directory: directory.appendingPathComponent("publications").path),
        sqliteEventStore(path: directory.appendingPathComponent("events.sqlite").path),
        FavaRelayPoolsBuilder(transport: webSocketTransport())
    )
    .routers(routers)
    .build()
}
