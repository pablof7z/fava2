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
        fava.logIn(.signer(signer: alice.signer()))

        let filter = Filter().kinds([1]).authors(.live(fava.currentPubkey()))
        let rows = FeedRows(Feed(subscriptions: [fava.subscribe([filter])]))

        /// Rows and the feed's own list agree on every id, on the order, and on each event's
        /// signature, which a same-id upgrade changes. The list comes from a function of this
        /// fixture's crate: the product API has no way to read it whole.
        func agree() -> Bool {
            let events = listOfFeed(feed: rows.feed)
            return rows.items.count == events.count
                && zip(rows.items, events).allSatisfy { $0.id == $1.id() && $0.event.sig() == $1.sig() }
        }

        func publish(_ content: String, at time: UInt64) throws -> PublicationId {
            try fava.publish(.builder(EventBuilder().kind(kind: 1).setContent(content: content).createdAt(createdAt: time)))
                .start()
        }

        // Notes arrive out of order, so each lands at a different position, and each is signed
        // after it first appears: an upgrade in place.
        var ids: [PublicationId] = []
        for (content, time) in [("c", 300), ("a", 500), ("e", 100), ("b", 400), ("d", 200)] as [(String, UInt64)] {
            ids.append(try publish(content, at: time))
            await until("note \(content) is in the rows") { rows.items.contains { $0.event.content() == content } }
        }
        await until("five signed rows agree with the list") {
            rows.items.count == 5 && agree() && rows.items.allSatisfy { $0.event.sig() != nil }
        }
        XCTAssertEqual(rows.items.map { $0.event.content() }, ["a", "b", "c", "d", "e"])

        // A deletion removes a row from the middle.
        let doomed = try XCTUnwrap(fava.publication(ids[0])).snapshot().record().event()
        _ = try fava.publish(.builder(EventBuilder().kind(kind: 5).tagEvent(event: doomed).createdAt(createdAt: 600)))
            .start()
        await until("the deleted note leaves the rows") { rows.items.count == 4 && agree() }
        XCTAssertEqual(rows.items.map { $0.event.content() }, ["a", "b", "d", "e"])

        // Another key logs in: the filter's authors change, every row leaves and bob's arrive.
        fava.logIn(.signer(signer: bob.signer()))
        await until("alice's notes leave the rows") { rows.items.isEmpty && agree() }
        _ = try publish("bob 1", at: 700)
        _ = try publish("bob 2", at: 650)
        await until("bob's notes are in the rows") { rows.items.count == 2 && agree() }

        // Back to alice: her notes return at their places.
        fava.logIn(.signer(signer: alice.signer()))
        await until("alice's notes return and bob's leave") {
            rows.items.map({ $0.event.content() }) == ["a", "b", "d", "e"] && agree()
        }
        XCTAssertTrue(agree())
    }

    func testAFeedListenerTakenLateStartsFromTheWholeList() async throws {
        let fava = try appFava(in: directory, routers: [])
        let alice = LocalSigner.generate()
        fava.logIn(.signer(signer: alice.signer()))
        let filter = Filter().kinds([1]).authors(.keys([alice.publicKey()]))
        let first = FeedRows(Feed(subscriptions: [fava.subscribe([filter])]))
        for index in 0..<3 {
            _ = try fava.publish(.builder(EventBuilder().kind(kind: 1).setContent(content: "n\(index)").createdAt(createdAt: UInt64(100 + index))))
                .start()
        }
        await until("three rows") { first.items.count == 3 }

        // A second copy made later is told the whole list as insertions, then follows.
        let second = FeedRows(first.feed)
        await until("the second copy has the whole list") { second.items.map(\.id) == first.items.map(\.id) }
        _ = try fava.publish(.builder(EventBuilder().kind(kind: 1).setContent(content: "later").createdAt(createdAt: 900)))
            .start()
        await until("both copies follow") { first.items.count == 4 && second.items.map(\.id) == first.items.map(\.id) }
    }
}
