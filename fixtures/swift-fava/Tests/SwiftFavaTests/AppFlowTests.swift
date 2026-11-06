import Fava
import XCTest

/// What an app does against a relay, reading everything through the one door Swift has: live
/// values and feeds, observed on the main actor.
@MainActor
final class AppFlowTests: XCTestCase {
    private var directories: [URL] = []

    override func tearDown() async throws {
        for directory in directories { try? FileManager.default.removeItem(at: directory) }
    }

    private func makeFava(indexer: RelayUrl) throws -> Fava {
        let directory = try makeDirectory()
        directories.append(directory)
        return try appFava(in: directory, routers: [outboxRouter(indexers: [indexer]), fallbackRouter()])
    }

    private func relayUrl() throws -> RelayUrl {
        let text = try XCTUnwrap(
            ProcessInfo.processInfo.environment["FAVA_RELAY_URL"],
            "FAVA_RELAY_URL names the local relay: run this test through fixtures/swift-fava/README.md"
        )
        return try RelayUrl.parse(text: text)
    }

    func testLoggingInChangesTheCurrentKeyAndPublishingWithoutASignerThrows() async throws {
        let relay = try RelayUrl.parse(text: "wss://relay.example")
        let fava = try makeFava(indexer: relay)
        let current = Observed(fava.currentPubkey())
        XCTAssertNil(current.value)

        let signer = LocalSigner.generate()
        fava.logIn(session: Session.signer(signer: signer.signer()))
        await until("the current key is the signer's") { current.value == signer.publicKey() }

        // A read-only session cannot sign, and the refusal is a thrown Rust error.
        let readOnly = try PublicKey.fromHex(text: String(repeating: "07", count: 32))
        fava.logIn(session: Session.readOnly(key: readOnly))
        await until("the current key is the read-only key") { current.value == readOnly }
        let note = EventBuilder().kind(kind: 1).setContent(content: "unsigned")
        XCTAssertThrowsError(try fava.publish(event: .builder(note)).onlyOnRelays(relays: [relay]).start()) { error in
            guard case PublishError.NoSigner = error else { return XCTFail("\(error)") }
        }

        fava.logOut()
        await until("nobody is logged in") { current.value == nil }
    }

    func testAnAppConstructsLogsInShowsItsFeedPublishesAndIsPushedItsOwnEvent() async throws {
        let relay = try relayUrl()
        let fava = try makeFava(indexer: relay)

        // Log in with a local key. Where the key is kept is the app's: it has its bytes.
        let signer = LocalSigner.generate()
        XCTAssertEqual(try LocalSigner.fromPrivateKeyBytes(bytes: signer.privateKeyBytes()).publicKey(), signer.publicKey())
        fava.logIn(session: Session.signer(signer: signer.signer()))
        let current = Observed(fava.currentPubkey())
        XCTAssertEqual(current.value, signer.publicKey())

        // Show a feed of the logged-in author's notes.
        let text = "hello from swift \(UUID().uuidString)"
        let filter = Filter().kinds(kinds: [1]).authors(authors: .live(fava.currentPubkey()))
        let feed = Feed(subscriptions: [fava.subscribe(filters: [filter]).onRelays(relays: [relay])])
        let rows = FeedRows(feed)

        // Publish: the builder is finalized and signed by the logged-in signer.
        let id = try fava.publish(event: .builder(EventBuilder().kind(kind: 1).setContent(content: text)))
            .onRelays(relays: [relay])
            .start()

        // The note is pushed into the feed, and the relay's answer is the publication's state.
        await until("the note is pushed into the feed") { rows.contains { $0.event.content() == text } }
        let publication = Observed(try XCTUnwrap(fava.publication(id: id)))
        await until("the relay accepts the note") {
            publication.value.record().acceptedRelays().contains(relay)
        }

        let state = publication.value
        let event = state.record().event()
        XCTAssertNil(state.signingError())
        XCTAssertEqual(event.content(), text)
        XCTAssertEqual(event.pubkey(), signer.publicKey())
        XCTAssertNoThrow(try event.verify())
        guard case .accepted = state.record().answers().first?.answer else { return XCTFail("\(state.record().answers())") }

        // The relay holds the note: another app, with a cache of its own, is sent it.
        let other = try makeFava(indexer: relay)
        let theirs = Filter().kinds(kinds: [1]).authors(authors: .keys([signer.publicKey()]))
        let theirRows = FeedRows(Feed(subscriptions: [other.subscribe(filters: [theirs]).onRelays(relays: [relay])]))
        await until("the relay sends the note to another client") { theirRows.contains { $0.id == event.id() } }
    }
}
