import XCTest

/// Drives the app against real relays. Each test names its own data directory, so it starts with no
/// key and an empty cache; a relaunch inside a test reuses it.
@MainActor
class ShowcaseTestCase: XCTestCase {
    let patient: TimeInterval = 90

    override func setUp() { continueAfterFailure = false }

    func launch(_ directory: String) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchEnvironment["SHOWCASE_DATA_DIRECTORY"] = directory
        app.launch()
        return app
    }

    func freshDirectory() -> String {
        NSTemporaryDirectory() + "showcase-" + UUID().uuidString
    }

    func notes(_ app: XCUIApplication) -> XCUIElementQuery {
        app.descendants(matching: .any).matching(identifier: "note")
    }

    func screenshot(_ name: String) {
        let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    /// Runs the main run loop until `condition` holds or `timeout` passes, then says which.
    func waitUntil(_ timeout: TimeInterval, _ condition: () -> Bool) -> Bool {
        let deadline = Date(timeIntervalSinceNow: timeout)
        while !condition() {
            if Date() > deadline { return false }
            RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.25))
        }
        return true
    }

    /// The number of REQs Rust says are open, read from the Relays tab.
    func openRequests(_ app: XCUIApplication) -> Int {
        app.tabBars.buttons["Relays"].tap()
        let label = app.staticTexts["open-requests"]
        XCTAssertTrue(label.waitForExistence(timeout: 10))
        return Int(label.label.filter(\.isNumber)) ?? -1
    }

    /// The open REQs once the count has stayed the same for three reads two seconds apart.
    func settledOpenRequests(_ app: XCUIApplication, timeout: TimeInterval = 90) -> Int {
        var last = openRequests(app)
        var same = 0
        _ = waitUntil(timeout) {
            RunLoop.current.run(until: Date(timeIntervalSinceNow: 2))
            let now = openRequests(app)
            same = now == last ? same + 1 : 0
            last = now
            return same >= 3
        }
        return last
    }
}

final class ShowcaseUITests: ShowcaseTestCase {
    /// Read half: real notes with real names from the seeded account's follows, then a profile.
    func testHomeShowsFollowsNotesWithResolvedNamesAndTappingAnAuthorOpensTheirProfile() {
        let app = launch(freshDirectory())
        let first = notes(app).firstMatch
        XCTAssertTrue(first.waitForExistence(timeout: patient), "no home rows arrived from relays")

        // A name Rust resolved from a kind 0 is not the shortened npub the row starts with.
        let resolved = app.staticTexts.matching(identifier: "author")
            .matching(NSPredicate(format: "label != '' AND NOT (label BEGINSWITH 'npub1')")).firstMatch
        XCTAssertTrue(resolved.waitForExistence(timeout: patient), "no author name was resolved")
        screenshot("home")

        first.tap()
        XCTAssertTrue(app.navigationBars["Profile"].waitForExistence(timeout: 10))
        XCTAssertTrue(notes(app).firstMatch.waitForExistence(timeout: patient), "no profile notes arrived")
        screenshot("profile")
    }

    /// Navigating back from a profile releases its feed: the REQs it opened close.
    func testLeavingAProfileClosesItsRequests() {
        let app = launch(freshDirectory())
        XCTAssertTrue(notes(app).firstMatch.waitForExistence(timeout: patient), "no home rows arrived")
        XCTAssertTrue(
            app.staticTexts.matching(identifier: "author")
                .matching(NSPredicate(format: "NOT (label BEGINSWITH 'npub1')")).firstMatch
                .waitForExistence(timeout: patient))

        // Home's own REQs are settled when the count stops moving.
        var before = openRequests(app)
        _ = waitUntil(20) {
            let now = openRequests(app)
            defer { before = now }
            return now == before
        }

        app.tabBars.buttons["Home"].tap()
        notes(app).firstMatch.tap()
        XCTAssertTrue(app.navigationBars["Profile"].waitForExistence(timeout: 10))
        XCTAssertTrue(notes(app).firstMatch.waitForExistence(timeout: patient), "no profile notes arrived")
        let during = openRequests(app)
        XCTAssertGreaterThan(during, before, "the profile opened no REQ")

        app.tabBars.buttons["Home"].tap()
        app.navigationBars["Profile"].buttons.firstMatch.tap()
        _ = openRequests(app)
        XCTAssertTrue(
            waitUntil(30) { openRequests(app) <= before },
            "the profile's REQs stayed open: \(before) before, \(during) during, \(openRequests(app)) after")
    }

    /// Full: create a key, publish a real signed note, see a relay accept it, relaunch and be
    /// logged in with the note shown.
    func testACreatedKeyPublishesANoteAndSurvivesARelaunch() {
        let directory = freshDirectory()
        var app = launch(directory)
        let text = "fava showcase \(UUID().uuidString.prefix(8))"

        app.tabBars.buttons["Account"].tap()
        app.buttons["Create a key"].tap()
        app.buttons["Compose"].tap()
        let field = app.textFields["note-text"]
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        field.tap()
        field.typeText(text)
        app.buttons["Post"].tap()

        // Rust's text: a signature is 128 hex digits; a relay's row ends in its answer.
        let signed = app.staticTexts.matching(identifier: "signature")
            .matching(NSPredicate(format: "label MATCHES '[0-9a-f]{128}'")).firstMatch
        XCTAssertTrue(signed.waitForExistence(timeout: 10), "the note was not signed")
        let accepted = app.staticTexts.matching(identifier: "delivery")
            .matching(NSPredicate(format: "label CONTAINS ': accepted'")).firstMatch
        XCTAssertTrue(accepted.waitForExistence(timeout: patient), "no relay accepted the note")
        screenshot("compose-result")

        app.buttons["Done"].tap()
        XCTAssertTrue(app.staticTexts[text].waitForExistence(timeout: 10), "the note is not in own notes")

        app.terminate()
        app = launch(directory)
        app.tabBars.buttons["Account"].tap()
        XCTAssertTrue(app.buttons["Compose"].waitForExistence(timeout: 10), "relaunch is not logged in")
        XCTAssertTrue(app.staticTexts[text].waitForExistence(timeout: 20), "the note is not shown after relaunch")
        screenshot("relaunch")
    }

    /// A key file that is not a key leaves the app read-only, and Account says why.
    func testACorruptKeyFileLeavesTheAppReadOnlyAndAccountSaysSo() throws {
        let directory = freshDirectory()
        try FileManager.default.createDirectory(atPath: directory, withIntermediateDirectories: true)
        try Data([1, 2, 3]).write(to: URL(filePath: directory + "/private-key"))
        let app = launch(directory)
        XCTAssertTrue(notes(app).firstMatch.waitForExistence(timeout: patient), "no home rows arrived")

        app.tabBars.buttons["Account"].tap()
        let problem = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'The saved key'")).firstMatch
        XCTAssertTrue(problem.waitForExistence(timeout: 10), "Account does not say the key file is bad")
        XCTAssertTrue(app.buttons["Create a key"].exists)
    }
}
