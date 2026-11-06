import XCTest
import os

/// The scroll measurement of docs/specs/swift-bindings.md "Verification": page Home to at least
/// 3,000 rows, swipe fast up and down 50 times while notes keep arriving, from an empty cache and
/// again after a relaunch with the cache full. The hitch ratio is XCTest's; the main-actor times of
/// `FeedRows.apply`, `Observed.init` and `Observed.reread` are signposts that
/// `examples/fava-showcase/measure/signposts.py` reads from `log stream` (see the README), where
/// this test also marks its phases and results.
final class ScrollUITests: ShowcaseTestCase {
    private let targetRows = 3000
    private let swipes = 50
    private let flingsPerRead = 10
    private let marks = OSSignposter(subsystem: "fava2.uitest", category: "scroll")

    private func rowCount(_ app: XCUIApplication) -> Int {
        let count = app.staticTexts["count"]
        guard count.waitForExistence(timeout: 10) else { return 0 }
        // "2,108 notes": the number is the part before the space, grouping separators removed.
        return Int(count.label.prefix { $0 != " " }.filter(\.isNumber)) ?? 0
    }

    /// One fling: a short drag at fling velocity between two points of the window. A swipe on the
    /// list element resolves the element first, a snapshot of a list that holds thousands of rows,
    /// and covered about one row a second; the coordinates of the window need no snapshot.
    private func fling(_ app: XCUIApplication, up: Bool) {
        let high = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.25))
        let low = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.85))
        let (from, to) = up ? (low, high) : (high, low)
        // `.fast` is 500 pt/s, which moves a few rows per gesture; a fling is several times that.
        from.press(forDuration: 0.02, thenDragTo: to, withVelocity: 4000, thenHoldForDuration: 0)
    }

    /// One run: fill the list, then swipe.
    private func scroll(_ app: XCUIApplication, run: String, hitch: Bool) {
        XCTAssertTrue(notes(app).firstMatch.waitForExistence(timeout: patient), "\(run): no rows")
        let restingRequests = settledOpenRequests(app)
        app.tabBars.buttons["Home"].tap()

        // Page: each row that appears tells the feed, which asks for 100 older ones when the row
        // reaches its boundary, so flinging to the end loads more. The count is read every
        // `flingsPerRead` flings: reading it is a query of the screen.
        marks.emitEvent("phase", "\(run, privacy: .public) paging")
        let paging = Date()
        // It stops when the target is reached or the list has not grown for two minutes.
        var best = 0
        var grew = Date()
        _ = waitUntil(900) {
            for _ in 0..<flingsPerRead { fling(app, up: true) }
            let now = rowCount(app)
            if now > best { best = now; grew = Date() }
            return now >= targetRows || -grew.timeIntervalSinceNow > 120
        }
        let loaded = rowCount(app)
        let pagingSeconds = Int(-paging.timeIntervalSinceNow)
        if loaded < targetRows {
            // Recorded, and the run goes on: the numbers below are then for `loaded` rows.
            record(XCTIssue(
                type: .assertionFailure,
                compactDescription: "\(run): paging stopped at \(loaded) rows after \(pagingSeconds) s, short of \(targetRows)"))
        }

        // Swipe fast up and down while notes arrive.
        marks.emitEvent("phase", "\(run, privacy: .public) swiping")
        let swipes = swipes
        let swipe = {
            for _ in 0..<swipes {
                self.fling(app, up: true)
                self.fling(app, up: false)
            }
        }
        // XCTest records one set of metrics per test method, so only the first run has the hitch ratio.
        if hitch, #available(iOS 26.0, *) {
            let options = XCTMeasureOptions()
            options.iterationCount = 1
            measure(metrics: [XCTHitchMetric(application: app)], options: options, block: swipe)
        } else {
            swipe()
        }
        marks.emitEvent("phase", "\(run, privacy: .public) done")
        let rowsAfter = rowCount(app)

        // Back at the top, the open REQs are what the visible rows need.
        // Tapping the selected tab scrolls a list to its top; a few swipes make sure.
        app.tabBars.buttons["Home"].tap()
        for _ in 0..<5 { fling(app, up: false) }
        let settledRequests = settledOpenRequests(app)
        let result = "\(run) rows_loaded=\(loaded) rows_after=\(rowsAfter) paging_seconds=\(pagingSeconds) swipes=\(swipes) open_reqs_before=\(restingRequests) open_reqs_after=\(settledRequests)"
        marks.emitEvent("result", "\(result, privacy: .public)")
        add(XCTAttachment(string: result))
        app.tabBars.buttons["Home"].tap()
        screenshot("scroll-\(run)")
    }

    func testFastScrollFromAnEmptyCacheThenAfterARelaunchWithTheCacheFull() {
        // A run short of 3,000 rows is recorded and the swipes still run, so there are numbers.
        continueAfterFailure = true
        let directory = freshDirectory()
        var app = launch(directory)
        scroll(app, run: "empty-cache", hitch: true)
        app.terminate()
        app = launch(directory)
        scroll(app, run: "full-cache", hitch: false)
    }
}
