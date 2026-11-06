import AppKit
import Fava
import SwiftUI
import Vision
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

/// A row over a live value the screen already holds: `Live(source)`, with no closure.
private struct HeldSourceRow: View {
    @Live var current: PublicKey?
    let drew: @MainActor (PublicKey?) -> Void

    init(_ source: LiveCurrentPubkey, drew: @escaping @MainActor (PublicKey?) -> Void) {
        _current = Live(source)
        self.drew = drew
    }

    var body: some View {
        drew(current)
        return Text(current?.toHex() ?? "nobody")
    }
}

private struct Screen: View {
    let account: PublicKey
    let keys: [PublicKey]
    let tick: Int
    let record: Record
    @Held var rows: FeedRows

    /// The feed is of `account`'s notes: `account` is its input, and nothing else is.
    init(account: PublicKey, keys: [PublicKey], tick: Int, record: Record) {
        self.account = account
        self.keys = keys
        self.tick = tick
        self.record = record
        _rows = Held(account) { fava in
            record.feeds += 1
            return FeedRows(Feed(subscriptions: [
                fava.subscribe([Filter().kinds([1]).authors(.keys([account]))])
            ]))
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

        let host = NSHostingController(rootView: environment(Screen(account: one, keys: [one, two], tick: 0, record: record)))
        let window = NSWindow(contentViewController: host)
        window.setContentSize(NSSize(width: 300, height: 300))
        host.view.layoutSubtreeIfNeeded()

        XCTAssertEqual(record.made, [one: 1, two: 1])
        XCTAssertEqual(record.feeds, 1)

        // The parent evaluates its body again and again: nothing resubscribes.
        for tick in 1...5 {
            host.rootView = environment(Screen(account: one, keys: [one, two], tick: tick, record: record))
            host.view.layoutSubtreeIfNeeded()
        }
        XCTAssertEqual(record.made, [one: 1, two: 1], "a re-rendered parent resubscribed")
        XCTAssertEqual(record.feeds, 1, "a re-rendered parent made another feed")

        // The row at index 1 now shows another key: its closure runs for the new key, once, and
        // the old key's live value is released. The row at index 0 is left alone.
        host.rootView = environment(Screen(account: one, keys: [one, three], tick: 6, record: record))
        host.view.layoutSubtreeIfNeeded()
        XCTAssertEqual(record.made, [one: 1, two: 1, three: 1], "a reused row kept its stale key or the other row resubscribed")
        XCTAssertNil(record.sources[two]?.first?.source, "the previous key's live value is still held")
        XCTAssertNotNil(record.sources[one]?.first?.source)
        XCTAssertNotNil(record.sources[three]?.first?.source)
        XCTAssertEqual(record.feeds, 1, "a change the feed does not depend on made another feed")

        // Back to the first key at index 1: a new subscription, as the inputs differ.
        host.rootView = environment(Screen(account: one, keys: [one, two], tick: 7, record: record))
        host.view.layoutSubtreeIfNeeded()
        XCTAssertEqual(record.made, [one: 1, two: 2, three: 1])
        XCTAssertNil(record.sources[three]?.first?.source)

        // The feed's input changes: the feed is made again for it, not kept stale.
        host.rootView = environment(Screen(account: two, keys: [one, two], tick: 8, record: record))
        host.view.layoutSubtreeIfNeeded()
        XCTAssertEqual(record.feeds, 2, "a screen kept its feed of the previous account")
        withExtendedLifetime(window) {}
    }

    func testAPushedChangeRedrawsTheRowsThatShowItWithoutMakingTheirValuesAgain() async throws {
        let fava = try appFava(in: directory, routers: [])
        let record = Record()
        let (one, two) = (try key(1), try key(2))
        let host = NSHostingController(
            rootView: AnyView(Screen(account: one, keys: [one, two], tick: 0, record: record).environment(\.fava, fava))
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
        fava.logIn(.signer(signer: LocalSigner.generate().signer()))
        await fulfillment(of: [drawn], timeout: 10)

        XCTAssertEqual(record.made, [one: 1, two: 1])
        withExtendedLifetime(window) {}
    }

    func testALiveOverASourceTheViewHoldsRedrawsWhenItChanges() async throws {
        let fava = try appFava(in: directory, routers: [])
        let source = fava.currentPubkey()
        let signer = LocalSigner.generate()
        let drawn = expectation(description: "the row draws the signer's key")
        drawn.assertForOverFulfill = false
        let host = NSHostingController(
            rootView: AnyView(HeldSourceRow(source) { key in
                if key == signer.publicKey() { drawn.fulfill() }
            }.environment(\.fava, fava))
        )
        let window = NSWindow(contentViewController: host)
        window.setContentSize(NSSize(width: 300, height: 100))
        host.view.layoutSubtreeIfNeeded()

        fava.logIn(.signer(signer: signer.signer()))
        await fulfillment(of: [drawn], timeout: 10)
        withExtendedLifetime(window) {}
    }

    /// The screen in `FeedScreen.swift`, the Swift an app writes for a feed with its authors' names,
    /// draws every note and each author's name over notes and a profile that are already known:
    /// the name Rust gives (`display_name` is empty, so `name`), and for an author with no profile
    /// the app's shortened npub.
    func testAFeedScreenWithAuthorNamesDrawsItsRowsAndNames() async throws {
        let fava = try appFava(in: directory, routers: [])
        let (alice, bob) = (LocalSigner.generate(), LocalSigner.generate())
        fava.logIn(.signer(signer: alice.signer()))
        let profile = EventBuilder().kind(0).setContent("{\"name\":\"alice\",\"display_name\":\"\"}")
        _ = try fava.publish(.builder(profile)).start()
        for index in 0..<2 {
            _ = try fava.publish(.builder(EventBuilder().kind(1).setContent("alice note \(index)")))
                .start()
        }
        fava.logIn(.signer(signer: bob.signer()))
        _ = try fava.publish(.builder(EventBuilder().kind(1).setContent("bob note"))).start()
        let authors = [alice.publicKey(), bob.publicKey()]
        let witness = FeedRows(Feed(subscriptions: [fava.subscribe([Filter().kinds([1]).authors(.keys(authors))])]))
        await until("the notes are known") { witness.items.count == 3 }

        let host = NSHostingController(rootView: AnyView(FeedScreen(authors: authors).environment(\.fava, fava)))
        let window = NSWindow(contentViewController: host)
        window.setContentSize(NSSize(width: 300, height: 400))
        window.orderFrontRegardless()
        host.view.layoutSubtreeIfNeeded()

        // AppKit builds the list's rows on its own schedule and tells nobody, so this is the one
        // place a test waits by looking: until the list has a row for each note.
        let list = try XCTUnwrap(find(NSOutlineView.self, in: host.view))
        let deadline = ContinuousClock.now + .seconds(10)
        while list.numberOfRows < 3 && ContinuousClock.now < deadline {
            try await Task.sleep(for: .milliseconds(10))
        }
        XCTAssertEqual(list.numberOfRows, 3, "the list has a row for each note")
        host.view.layoutSubtreeIfNeeded()

        // What the screen drew, read back from its pixels.
        let drawn = try recognizedLines(in: list)
        let bobShortened = String(try encode(value: .npub(bob.publicKey())).prefix(12))
        XCTAssertEqual(drawn.filter { $0 == "alice" }.count, 2, "alice's name is drawn on each of her rows: \(drawn)")
        XCTAssertTrue(drawn.contains("alice note 0") && drawn.contains("alice note 1") && drawn.contains("bob note"), "\(drawn)")
        XCTAssertTrue(drawn.contains { $0.hasPrefix("npub1") }, "bob has no profile, so his row shows the shortened npub \(bobShortened): \(drawn)")
        XCTAssertFalse(drawn.contains { $0.isEmpty }, "an empty name was drawn")
        withExtendedLifetime(window) {}
    }

    private func find<V: NSView>(_ type: V.Type, in view: NSView) -> V? {
        if let found = view as? V { return found }
        return view.subviews.lazy.compactMap { self.find(type, in: $0) }.first
    }

    /// The lines of text in the view's pixels.
    private func recognizedLines(in view: NSView) throws -> [String] {
        let bounds = view.bounds
        let rep = try XCTUnwrap(view.bitmapImageRepForCachingDisplay(in: bounds))
        view.cacheDisplay(in: bounds, to: rep)
        let image = try XCTUnwrap(rep.cgImage)
        let request = VNRecognizeTextRequest()
        request.recognitionLevel = .accurate
        request.usesLanguageCorrection = false
        try VNImageRequestHandler(cgImage: image).perform([request])
        return (request.results ?? []).compactMap { $0.topCandidates(1).first?.string }
    }
}
