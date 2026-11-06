import Fava
import XCTest

/// `FeedRows` applies the positions `fava-feed` computed and nothing else: after a scripted run of
/// insertions at every position, same-id upgrades, a deletion and two refilters, its rows are the
/// feed's own list.
@MainActor
final class FeedRowsTests: XCTestCase {
    private var directory: URL!

    override func setUp() async throws {
        directory = try makeDirectory()
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: directory)
    }

    func testRowsAppliedFromTheFeedsStepsEndEqualToItsList() async throws {
        // No router: publishing stores the note locally and does no relay work.
        let fava = try appFava(in: directory, routers: [])
        let (alice, bob) = (LocalSigner.generate(), LocalSigner.generate())
        fava.logIn(session: .signer(signer: alice.signer()))

        let filter = Filter().kinds(kinds: [1]).authors(authors: .live(fava.currentPubkey()))
        let feed = Feed(subscriptions: [fava.subscribe(filters: [filter])])
        let list = Observed(feed.events())
        let rows = FeedRows(feed)

        /// Rows and list agree on every id, on the order, and on each event's signature, which a
        /// same-id upgrade changes.
        func agree() -> Bool {
            let events = list.value
            return rows.count == events.count
                && zip(rows, events).allSatisfy { $0.id == $1.id() && $0.event.sig() == $1.sig() }
        }

        func publish(_ content: String, at time: UInt64) throws -> PublicationId {
            try fava.publish(event: .builder(EventBuilder().kind(kind: 1).setContent(content: content).createdAt(createdAt: time)))
                .start()
        }

        // Notes arrive out of order, so each lands at a different position, and each is signed
        // after it first appears: an upgrade in place.
        var ids: [PublicationId] = []
        for (content, time) in [("c", 300), ("a", 500), ("e", 100), ("b", 400), ("d", 200)] as [(String, UInt64)] {
            ids.append(try publish(content, at: time))
            await until("note \(content) is in the rows") { rows.contains { $0.event.content() == content } }
        }
        await until("five signed rows agree with the list") {
            rows.count == 5 && agree() && rows.allSatisfy { $0.event.sig() != nil }
        }
        XCTAssertEqual(rows.map { $0.event.content() }, ["a", "b", "c", "d", "e"])

        // A deletion removes a row from the middle.
        let doomed = try XCTUnwrap(fava.publication(id: ids[0])).snapshot().record().event()
        _ = try fava.publish(event: .builder(EventBuilder().kind(kind: 5).tagEvent(event: doomed).createdAt(createdAt: 600)))
            .start()
        await until("the deleted note leaves the rows") { rows.count == 4 && agree() }
        XCTAssertEqual(rows.map { $0.event.content() }, ["a", "b", "d", "e"])

        // Another key logs in: the filter's authors change, every row leaves and bob's arrive.
        fava.logIn(session: .signer(signer: bob.signer()))
        await until("alice's notes leave the rows") { rows.isEmpty && agree() }
        _ = try publish("bob 1", at: 700)
        _ = try publish("bob 2", at: 650)
        await until("bob's notes are in the rows") { rows.count == 2 && agree() }

        // Back to alice: her notes return at their places.
        fava.logIn(session: .signer(signer: alice.signer()))
        await until("alice's notes return and bob's leave") {
            rows.map({ $0.event.content() }) == ["a", "b", "d", "e"] && agree()
        }
        XCTAssertTrue(agree())
    }

    func testAFeedListenerTakenLateStartsFromTheWholeList() async throws {
        let fava = try appFava(in: directory, routers: [])
        let alice = LocalSigner.generate()
        fava.logIn(session: .signer(signer: alice.signer()))
        let filter = Filter().kinds(kinds: [1]).authors(authors: .keys([alice.publicKey()]))
        let feed = Feed(subscriptions: [fava.subscribe(filters: [filter])])
        let first = FeedRows(feed)
        for index in 0..<3 {
            _ = try fava.publish(event: .builder(EventBuilder().kind(kind: 1).setContent(content: "n\(index)").createdAt(createdAt: UInt64(100 + index))))
                .start()
        }
        await until("three rows") { first.count == 3 }

        // A second copy made later is told the whole list as insertions, then follows.
        let second = FeedRows(feed)
        await until("the second copy has the whole list") { second.map(\.id) == first.map(\.id) }
        _ = try fava.publish(event: .builder(EventBuilder().kind(kind: 1).setContent(content: "later").createdAt(createdAt: 900)))
            .start()
        await until("both copies follow") { first.count == 4 && second.map(\.id) == first.map(\.id) }
    }
}
