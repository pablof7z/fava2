import AppKit
import Fava
import SwiftUI
import XCTest

/// What the views below did: how often each closure ran, which live values still exist, and how
/// often each row drew.
@MainActor
private final class Record {
    var made: [PublicKey: Int] = [:]
    var feeds = 0
    var sources: [PublicKey: [WeakSource]] = [:]
    var bodies: [PublicKey: Int] = [:]
    var onBody: (@MainActor () -> Void)?
}

private struct WeakSource {
    weak var source: LiveCurrentPubkey?
}

/// A row that shows what a live value says for its key. The closure is what an app's `@Live`
/// writes to subscribe; here it counts, and returns a fresh live value each time.
private struct KeyRow: View {
    let key: PublicKey
    let record: Record
    @Live var current: PublicKey?

    init(key: PublicKey, record: Record) {
        self.key = key
        self.record = record
        _current = Live(key) { fava in
            record.made[key, default: 0] += 1
            let source = fava.currentPubkey()
            record.sources[key, default: []].append(WeakSource(source: source))
            return source
        }
    }

    var body: some View {
        record.bodies[key, default: 0] += 1
        record.onBody?()
        return Text(current?.toHex() ?? "nobody")
    }
}

private struct Screen: View {
    let keys: [PublicKey]
    let tick: Int
    let record: Record
    @Held var feed: Feed

    init(keys: [PublicKey], tick: Int, record: Record) {
        self.keys = keys
        self.tick = tick
        self.record = record
        _feed = Held { fava in
            record.feeds += 1
            return Feed(subscriptions: [fava.subscribe(filters: [Filter().kinds(kinds: [1])])])
        }
    }

    var body: some View {
        VStack {
            Text("render \(tick)")
            // The index is the identity, as in a list that reuses its rows: another key at the same
            // index is the same view.
            ForEach(keys.indices, id: \.self) { index in
                KeyRow(key: keys[index], record: record)
            }
        }
    }
}

@MainActor
final class HeldLiveTests: XCTestCase {
    private var directory: URL!

    override func setUp() async throws {
        directory = try makeDirectory()
        _ = NSApplication.shared
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: directory)
    }

    private func key(_ byte: UInt8) throws -> PublicKey {
        try PublicKey.fromHex(text: String(repeating: String(format: "%02x", byte), count: 32))
    }

    func testAClosureRunsOncePerViewAndInputsNotOncePerParentEvaluation() async throws {
        let fava = try appFava(in: directory, routers: [])
        let record = Record()
        let (one, two, three) = (try key(1), try key(2), try key(3))
        let environment = { (screen: Screen) in AnyView(screen.environment(\.fava, fava)) }

        let host = NSHostingController(rootView: environment(Screen(keys: [one, two], tick: 0, record: record)))
        let window = NSWindow(contentViewController: host)
        window.setContentSize(NSSize(width: 300, height: 300))
        host.view.layoutSubtreeIfNeeded()

        XCTAssertEqual(record.made, [one: 1, two: 1])
        XCTAssertEqual(record.feeds, 1)

        // The parent evaluates its body again and again: nothing resubscribes.
        for tick in 1...5 {
            host.rootView = environment(Screen(keys: [one, two], tick: tick, record: record))
            host.view.layoutSubtreeIfNeeded()
        }
        XCTAssertEqual(record.made, [one: 1, two: 1], "a re-rendered parent resubscribed")
        XCTAssertEqual(record.feeds, 1, "a re-rendered parent made another feed")

        // The row at index 1 now shows another key: its closure runs for the new key, once, and
        // the old key's live value is released. The row at index 0 is left alone.
        host.rootView = environment(Screen(keys: [one, three], tick: 6, record: record))
        host.view.layoutSubtreeIfNeeded()
        XCTAssertEqual(record.made, [one: 1, two: 1, three: 1], "a reused row kept its stale key or the other row resubscribed")
        XCTAssertNil(record.sources[two]?.first?.source, "the previous key's live value is still held")
        XCTAssertNotNil(record.sources[one]?.first?.source)
        XCTAssertNotNil(record.sources[three]?.first?.source)

        // Back to the first key at index 1: a new subscription, as the inputs differ.
        host.rootView = environment(Screen(keys: [one, two], tick: 7, record: record))
        host.view.layoutSubtreeIfNeeded()
        XCTAssertEqual(record.made, [one: 1, two: 2, three: 1])
        XCTAssertNil(record.sources[three]?.first?.source)
        withExtendedLifetime(window) {}
    }

    func testAPushedChangeRedrawsTheRowsThatShowItWithoutMakingTheirValuesAgain() async throws {
        let fava = try appFava(in: directory, routers: [])
        let record = Record()
        let (one, two) = (try key(1), try key(2))
        let host = NSHostingController(
            rootView: AnyView(Screen(keys: [one, two], tick: 0, record: record).environment(\.fava, fava))
        )
        let window = NSWindow(contentViewController: host)
        window.setContentSize(NSSize(width: 300, height: 300))
        host.view.layoutSubtreeIfNeeded()
        let before = record.bodies

        let drawn = expectation(description: "both rows draw again")
        drawn.expectedFulfillmentCount = 2
        drawn.assertForOverFulfill = false
        var redrawn: Set<PublicKey> = []
        record.onBody = {
            for key in [one, two] where record.bodies[key, default: 0] > before[key, default: 0] && redrawn.insert(key).inserted {
                drawn.fulfill()
            }
        }
        fava.logIn(session: .signer(signer: LocalSigner.generate().signer()))
        await fulfillment(of: [drawn], timeout: 10)

        XCTAssertEqual(record.made, [one: 1, two: 1])
        withExtendedLifetime(window) {}
    }

    /// The screen in `FeedScreen.swift`, the Swift an app writes for a feed with its authors' names,
    /// builds in a window over notes and a profile that are already known, without a failed
    /// precondition of `@Held` or `@Live`.
    func testAFeedScreenWithAuthorNamesBuildsAndLaysOut() async throws {
        let fava = try appFava(in: directory, routers: [])
        let alice = LocalSigner.generate()
        fava.logIn(session: .signer(signer: alice.signer()))
        let profile = EventBuilder().kind(kind: 0).setContent(content: "{\"name\":\"alice\"}")
        _ = try fava.publish(event: .builder(profile)).start()
        for index in 0..<3 {
            _ = try fava.publish(event: .builder(EventBuilder().kind(kind: 1).setContent(content: "note \(index)")))
                .start()
        }
        let authors = PublicKeyValues.live(fava.currentPubkey())
        let witness = FeedRows(Feed(subscriptions: [
            fava.subscribe(filters: [Filter().kinds(kinds: [1]).authors(authors: authors)])
        ]))
        await until("the notes are known") { witness.count == 3 }

        let host = NSHostingController(rootView: AnyView(FeedScreen(authors: authors).environment(\.fava, fava)))
        let window = NSWindow(contentViewController: host)
        window.setContentSize(NSSize(width: 300, height: 400))
        host.view.layoutSubtreeIfNeeded()
        withExtendedLifetime(window) {}
    }
}
