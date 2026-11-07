import XCTest
import os

/// The scroll measurement of docs/specs/swift-bindings.md "Verification": page Home to at least
/// 3,000 rows, swipe fast up and down 50 times while notes keep arriving, from an empty cache and
/// again after a relaunch with the cache full. The hitch ratio and the mean main-actor time of
/// `FeedRows.apply`, `Observed.init` and `Observed.reread` (`XCTOSSignpostMetric`) come out of the
/// `.xcresult`, so a device needs no cable. `XCTOSSignpostMetric` gives the mean duration of the
/// intervals, not p95 and not a count; `examples/fava-showcase/measure/signposts.py` reads those
/// from `log stream` (see the README), where this test also marks its phases and results.
///
/// XCTest records one set of metrics per test method, so each run is a method: the first (empty
/// cache) leaves its directory for the second, which relaunches on it (methods run in name order).
final class ScrollUITests: ShowcaseTestCase {
    private static var directory = ""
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
        // The drag stays in the left margin of the list (x = 2% of the window), where no row is, so a
        // touch that does not become a drag cannot open a note.
        let high = app.coordinate(withNormalizedOffset: CGVector(dx: 0.02, dy: 0.25))
        let low = app.coordinate(withNormalizedOffset: CGVector(dx: 0.02, dy: 0.85))
        let (from, to) = up ? (low, high) : (high, low)
        // `.fast` is 500 pt/s, which moves a few rows per gesture; a fling is several times that.
        from.press(forDuration: 0.02, thenDragTo: to, withVelocity: 4000, thenHoldForDuration: 0)
    }

    /// A fling that opened a note would measure a Profile; stop the test if the app left Home.
    private func requireHome(_ app: XCUIApplication, _ when: String) {
        let before = continueAfterFailure
        continueAfterFailure = false
        XCTAssertTrue(app.navigationBars["Home"].exists, "left Home \(when)")
        continueAfterFailure = before
    }

    /// One run: fill the list, then swipe.
    private func scroll(_ app: XCUIApplication, run: String) {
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
            requireHome(app, "while paging")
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
        requireHome(app, "before swiping")
        var metrics: [XCTMetric] = ["FeedRows.apply", "Observed.init", "Observed.reread"].map {
            XCTOSSignpostMetric(subsystem: "fava2.swift", category: "main-actor", name: $0)
        }
        if #available(iOS 26.0, *) { metrics.append(XCTHitchMetric(application: app)) }
        let options = XCTMeasureOptions()
        options.iterationCount = 1
        measure(metrics: metrics, options: options, block: swipe)
        marks.emitEvent("phase", "\(run, privacy: .public) done")
        requireHome(app, "after swiping")
        let rowsAfter = rowCount(app)

        // Back at the top, the open REQs are what the visible rows need.
        // Tapping the selected tab scrolls a list to its top; a few swipes make sure.
        app.tabBars.buttons["Home"].tap()
        for _ in 0..<5 { fling(app, up: false) }
        let settledRequests = settledOpenRequests(app)
        let result = "\(run) rows_loaded=\(loaded) rows_after=\(rowsAfter) paging_seconds=\(pagingSeconds) swipes=\(swipes) open_reqs_before=\(restingRequests) open_reqs_after=\(settledRequests)"
        marks.emitEvent("result", "\(result, privacy: .public)")
        let attachment = XCTAttachment(string: result)
        attachment.lifetime = .keepAlways
        add(attachment)
        app.tabBars.buttons["Home"].tap()
        screenshot("scroll-\(run)")
    }

    func test1FastScrollFromAnEmptyCache() {
        // A run short of 3,000 rows is recorded and the swipes still run, so there are numbers.
        continueAfterFailure = true
        Self.directory = freshDirectory()
        scroll(launch(Self.directory), run: "empty-cache")
    }

    func test2FastScrollAfterARelaunchWithTheCacheFull() throws {
        try XCTSkipIf(Self.directory.isEmpty, "the empty-cache test did not run")
        continueAfterFailure = true
        scroll(launch(Self.directory), run: "full-cache")
    }
}
