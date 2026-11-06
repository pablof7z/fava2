import Fava
import XCTest

/// Counts the wakes a live value pushes. Rust calls it from its own thread while the test reads
/// the count, so the compiler cannot see that `lock` guards every mutable property: hence
/// `@unchecked Sendable`, the one place this package needs it.
private final class Wakes: LiveListener, @unchecked Sendable {
    private let lock = NSLock()
    private var count = 0
    private let expectation: XCTestExpectation?
    private let duration: Duration

    init(expecting expectation: XCTestExpectation? = nil, taking duration: Duration = .zero) {
        self.expectation = expectation
        self.duration = duration
    }

    var total: Int { lock.withLock { count } }

    func changed() async {
        lock.withLock { count += 1 }
        expectation?.fulfill()
        try? await Task.sleep(for: duration)
    }
}

/// Counts the changes an `Observed` reports, tracking it again after each.
@MainActor
private final class Updates {
    private(set) var count = 0

    func track(_ observed: Observed<LiveEvent>) {
        withObservationTracking { _ = observed.value } onChange: {
            MainActor.assumeIsolated {
                self.count += 1
                self.track(observed)
            }
        }
    }
}

final class PipelineTests: XCTestCase {
    func testEventCrossesAsHandleAndFieldsReadOneAtATime() throws {
        let event = sampleEvent()
        XCTAssertEqual(event.content(), "hello")
        XCTAssertEqual(event.kind(), 1)
        XCTAssertEqual(event.createdAt(), 1_700_000_000)
        XCTAssertEqual(event.pubkey().toHex(), String(repeating: "07", count: 32))
        XCTAssertEqual(event.id(), event.computeId())
        XCTAssertEqual(event.tags(), [["t", "nostr"], ["e", String(repeating: "09", count: 32)]])
        XCTAssertNil(event.sig())
        XCTAssertNil(event.coordinate())
    }

    func testRustErrorsCrossAsThrownSwiftErrors() throws {
        XCTAssertThrowsError(try sampleEvent().verify()) { error in
            guard case VerifyError.Unsigned(let message) = error else { return XCTFail("\(error)") }
            XCTAssertEqual(message, "event has no signature")
        }
        // A malformed key never becomes a `PublicKey`, so no later call can receive one.
        XCTAssertThrowsError(try PublicKey.fromHex(text: "zz")) { error in
            XCTAssertTrue(error is ParseError)
        }
        XCTAssertThrowsError(try EventId.fromHex(text: String(repeating: "07", count: 31)))
        XCTAssertThrowsError(try RelayUrl.parse(text: "https://relay.example"))
        XCTAssertThrowsError(try decode(text: "npub1nope")) { error in
            XCTAssertTrue(error is Nip19Error)
        }
    }

    func testNip19RoundTripsThroughRust() throws {
        let key = try PublicKey.fromHex(text: String(repeating: "07", count: 32))
        let npub = try encode(value: .npub(key))
        XCTAssertTrue(npub.hasPrefix("npub1"))
        guard case .npub(let decoded) = try decode(text: npub) else { return XCTFail() }
        XCTAssertEqual(decoded, key)
        let nsec = try encode(value: .nsec(Data(repeating: 3, count: 32)))
        guard case .nsec(let bytes) = try decode(text: nsec) else { return XCTFail() }
        XCTAssertEqual(bytes, Data(repeating: 3, count: 32))
        XCTAssertTrue(try encodeEvent(event: sampleEvent(), relays: ["wss://relay.example"]).hasPrefix("nevent1"))
    }

    func testKeysAreEqualAndHashedByRust() throws {
        let hex = String(repeating: "07", count: 32)
        let one = try PublicKey.fromHex(text: hex)
        let same = try PublicKey.fromHex(text: hex.uppercased())
        let other = try PublicKey.fromHex(text: String(repeating: "08", count: 32))
        XCTAssertEqual(one, same)
        XCTAssertNotEqual(one, other)
        XCTAssertEqual(Set([one, same, other]).count, 2)
        XCTAssertEqual(try RelayUrl.parse(text: "wss://relay.example"), try RelayUrl.parse(text: "wss://relay.example/"))
        XCTAssertEqual(try RelayUrl.parse(text: "wss://relay.example/").asStr(), "wss://relay.example/")
    }

    func testKindRulesAreRusts() {
        XCTAssertTrue(isReplaceable(kind: 0))
        XCTAssertTrue(isAddressable(kind: 30023))
        XCTAssertTrue(isEphemeral(kind: 20001))
        XCTAssertFalse(isReplaceable(kind: 1))
    }

    func testCallsRunInsideTheSharedRuntime() async {
        XCTAssertEqual(spawnInRuntime(), 42)
        let text = await sleepThen(milliseconds: 20, text: "slept")
        XCTAssertEqual(text, "slept")
    }

    func testLiveWakeCrossesAndReadsTheNewValue() async throws {
        let source = Source()
        let live = source.live()
        XCTAssertEqual(live.snapshot().content(), "first")

        let woke = expectation(description: "a change wakes the listener")
        let listening = live.listen(listener: Wakes(expecting: woke))
        source.publish(content: "second")
        await fulfillment(of: [woke], timeout: 5)
        XCTAssertEqual(live.snapshot().content(), "second")
        withExtendedLifetime(listening) {}
    }

    func testChangesDuringAWakeGiveOneMoreWake() async throws {
        let source = Source()
        let wakes = Wakes(taking: .milliseconds(100))
        let listening = source.live().listen(listener: wakes)
        for index in 0..<200 { source.publish(content: "burst \(index)") }
        try await Task.sleep(for: .milliseconds(500))
        XCTAssertLessThanOrEqual(wakes.total, 3)
        XCTAssertEqual(source.live().snapshot().content(), "burst 199")
        withExtendedLifetime(listening) {}
    }

    func testDroppedListeningStopsWakes() async throws {
        let source = Source()
        let live = source.live()
        let wakes = Wakes()
        var listening: Listening? = live.listen(listener: wakes)
        source.publish(content: "one")
        try await Task.sleep(for: .milliseconds(200))
        XCTAssertEqual(wakes.total, 1)
        listening = nil
        _ = listening
        try await Task.sleep(for: .milliseconds(50))
        source.publish(content: "two")
        try await Task.sleep(for: .milliseconds(200))
        XCTAssertEqual(wakes.total, 1)
    }

    /// A4's claim: changes that land while the main actor is busy give one more update, not one
    /// each. The burst runs on the main actor with no suspension, so no wake can run inside it.
    @MainActor
    func testABurstWhileTheMainActorIsBusyGivesAtMostOneMoreUpdate() async throws {
        let source = Source()
        let observed = Observed(source.live())
        let updates = Updates()
        updates.track(observed)

        for index in 0..<2_000 { source.publish(content: "burst \(index)") }
        try await Task.sleep(for: .milliseconds(300))

        XCTAssertEqual(observed.value.content(), "burst 1999")
        XCTAssertGreaterThanOrEqual(updates.count, 1)
        XCTAssertLessThanOrEqual(updates.count, 2, "2,000 changes gave \(updates.count) updates")
    }

    @MainActor
    func testObservedRereadsOnTheMainActorAfterAWake() async throws {
        let source = Source()
        let observed = Observed(source.live())
        XCTAssertEqual(observed.value.content(), "first")
        let changed = expectation(description: "the observed value changes")
        withObservationTracking { _ = observed.value } onChange: { changed.fulfill() }
        source.publish(content: "second")
        await fulfillment(of: [changed], timeout: 5)
        XCTAssertEqual(observed.value.content(), "second")
    }
}
