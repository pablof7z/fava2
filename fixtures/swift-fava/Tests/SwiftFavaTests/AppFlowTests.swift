import Fava
import XCTest

/// What an app writes to hear a subscription. Rust calls these methods on the thread that
/// delivers an event, so they only record what was pushed and wake the waiter. The compiler cannot
/// see that `lock` guards the mutable state, hence `@unchecked Sendable`.
private final class Heard: ChangeListener, EventSeenListener, EoseListener, @unchecked Sendable {
    private let lock = NSLock()
    private var contents: [String] = []
    private var seenOn: [(id: EventId, relay: RelayUrl)] = []
    private let caughtUp: XCTestExpectation
    private let pushed: XCTestExpectation
    private let echoed: XCTestExpectation
    private let text: String

    init(text: String, caughtUp: XCTestExpectation, pushed: XCTestExpectation, echoed: XCTestExpectation) {
        // A note changes the subscription's events again when a relay accepts it and each time a
        // relay sends it, and a relay can send EOSE again after a reconnect.
        for expectation in [caughtUp, pushed, echoed] { expectation.assertForOverFulfill = false }
        self.text = text
        self.caughtUp = caughtUp
        self.pushed = pushed
        self.echoed = echoed
    }

    var changes: [String] { lock.withLock { contents } }
    var seen: [(id: EventId, relay: RelayUrl)] { lock.withLock { seenOn } }

    func changed(change: ObservationChange) {
        let added = change.addedOrUpdated().map { $0.content() }
        lock.withLock { contents += added }
        if added.contains(text) { pushed.fulfill() }
    }

    func seen(event: Event, relay: RelayUrl) {
        lock.withLock { seenOn.append((event.id(), relay)) }
        if event.content() == text { echoed.fulfill() }
    }

    func eose(subscription: Subscription, relay: RelayUrl) {
        caughtUp.fulfill()
    }
}

/// Wakes `check` after each change of a live value. It reads the snapshot itself.
private final class Watch: LiveListener, Sendable {
    let check: @Sendable () -> Void
    init(_ check: @escaping @Sendable () -> Void) { self.check = check }
    func changed() async { check() }
}

final class AppFlowTests: XCTestCase {
    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("fava-swift-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    /// Construction: a SQLite cache on disk, a JSON publication store, the WebSocket transport and
    /// the outbox router with a fallback.
    private func makeFava(indexer: RelayUrl) throws -> Fava {
        try Fava(
            publicationStore: jsonPublicationStore(directory: directory.appendingPathComponent("publications").path),
            eventCache: sqliteEventStore(path: directory.appendingPathComponent("events.sqlite").path),
            pool: FavaRelayPoolsBuilder(transport: webSocketTransport()),
            routers: [outboxRouter(indexers: [indexer]), fallbackRouter()]
        )
    }

    private func relayUrl() throws -> RelayUrl {
        let text = try XCTUnwrap(
            ProcessInfo.processInfo.environment["FAVA_RELAY_URL"],
            "FAVA_RELAY_URL names the local relay: run this test through fixtures/swift-fava/README.md"
        )
        return try RelayUrl.parse(text: text)
    }

    func testLoggingInWakesTheCurrentKeyAndPublishingWithoutASignerThrows() async throws {
        let relay = try RelayUrl.parse(text: "wss://relay.example")
        let fava = try makeFava(indexer: relay)
        let current = fava.currentPubkey()
        XCTAssertNil(current.snapshot())

        let woke = expectation(description: "logging in wakes the current key")
        let listening = current.listen(listener: Watch { woke.fulfill() })
        let signer = LocalSigner.generate()
        fava.logIn(session: Session.signer(signer: signer.signer()))
        await fulfillment(of: [woke], timeout: 5)
        XCTAssertEqual(current.snapshot(), signer.publicKey())
        withExtendedLifetime(listening) {}

        // A read-only session cannot sign, and the refusal is a thrown Rust error.
        fava.logIn(session: Session.readOnly(key: try PublicKey.fromHex(text: String(repeating: "07", count: 32))))
        let note = EventBuilder().kind(kind: 1).setContent(content: "unsigned")
        XCTAssertThrowsError(try fava.publish(event: .builder(note)).onlyOnRelays(relays: [relay]).start()) { error in
            guard case PublishError.NoSigner = error else { return XCTFail("\(error)") }
        }

        fava.logOut()
        XCTAssertNil(current.snapshot())
    }

    func testAnAppConstructsLogsInSubscribesPublishesAndIsPushedItsOwnEvent() async throws {
        let relay = try relayUrl()
        let fava = try makeFava(indexer: relay)

        // Log in with a local key. Where the key is kept is the app's: it has its bytes.
        let signer = LocalSigner.generate()
        XCTAssertEqual(try LocalSigner.fromPrivateKeyBytes(bytes: signer.privateKeyBytes()).publicKey(), signer.publicKey())
        fava.logIn(session: Session.signer(signer: signer.signer()))
        XCTAssertEqual(fava.currentPubkey().snapshot(), signer.publicKey())

        // Subscribe with a filter: the logged-in author's notes.
        let text = "hello from swift \(UUID().uuidString)"
        let caughtUp = expectation(description: "the relay answers the REQ with EOSE")
        let pushed = expectation(description: "the note is pushed to the subscription")
        let echoed = expectation(description: "the relay sends the note back on the open REQ")
        let heard = Heard(text: text, caughtUp: caughtUp, pushed: pushed, echoed: echoed)
        let filter = Filter().kinds(kinds: [1]).authors(authors: .live(fava.currentPubkey()))
        let subscription = fava.subscribe(filters: [filter])
            .onRelays(relays: [relay])
            .onChange(listener: heard)
            .onEventSeen(listener: heard)
            .onEose(listener: heard)
            .start()
        await fulfillment(of: [caughtUp], timeout: 10)

        // Publish: the builder is finalized and signed by the logged-in signer.
        let id = try fava.publish(event: .builder(EventBuilder().kind(kind: 1).setContent(content: text)))
            .onRelays(relays: [relay])
            .start()

        // The note is pushed to the subscription, and the relay's answer is the publication's state.
        await fulfillment(of: [pushed], timeout: 10)
        let publication = try XCTUnwrap(fava.publication(id: id))
        let accepted = expectation(description: "the relay accepts the note")
        let check: @Sendable () -> Void = {
            if publication.snapshot().record().acceptedRelays().contains(relay) { accepted.fulfill() }
        }
        let listening = publication.listen(listener: Watch(check))
        check()
        await fulfillment(of: [accepted], timeout: 10)

        let state = publication.snapshot()
        let event = state.record().event()
        XCTAssertNil(state.signingError())
        XCTAssertEqual(event.content(), text)
        XCTAssertEqual(event.pubkey(), signer.publicKey())
        XCTAssertNoThrow(try event.verify())
        guard case .accepted = state.record().answers().first?.answer else { return XCTFail("\(state.record().answers())") }

        // The relay sent the note back on the open REQ, as an EVENT frame.
        await fulfillment(of: [echoed], timeout: 10)
        XCTAssertTrue(heard.seen.contains { $0.id == event.id() && $0.relay == relay })
        XCTAssertTrue(heard.changes.contains(text))

        // The cache is a SQLite database on disk.
        XCTAssertTrue(FileManager.default.fileExists(atPath: directory.appendingPathComponent("events.sqlite").path))

        subscription.stop()
        withExtendedLifetime(listening) {}
    }
}
