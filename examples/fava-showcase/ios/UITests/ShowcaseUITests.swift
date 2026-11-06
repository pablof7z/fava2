import XCTest

/// Drives the app against real relays. Each test names its own data directory, so it starts with no
/// key and an empty cache; a relaunch inside a test reuses it.
@MainActor
final class ShowcaseUITests: XCTestCase {
    private let patient: TimeInterval = 90

    override func setUp() { continueAfterFailure = false }

    private func launch(_ directory: String) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchEnvironment["SHOWCASE_DATA_DIRECTORY"] = directory
        app.launch()
        return app
    }

    private func freshDirectory() -> String {
        NSTemporaryDirectory() + "showcase-" + UUID().uuidString
    }

    private func notes(_ app: XCUIApplication) -> XCUIElementQuery {
        app.descendants(matching: .any).matching(identifier: "note")
    }

    private func screenshot(_ name: String) {
        let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    /// Read half: real notes with real names from the seeded account's follows, then a profile.
    func testHomeShowsFollowsNotesAndTappingAnAuthorOpensTheirProfile() {
        let app = launch(freshDirectory())
        let first = notes(app).firstMatch
        XCTAssertTrue(first.waitForExistence(timeout: patient), "no home rows arrived from relays")
        screenshot("home")

        first.tap()
        XCTAssertTrue(app.navigationBars["Profile"].waitForExistence(timeout: 10))
        XCTAssertTrue(notes(app).firstMatch.waitForExistence(timeout: patient), "no profile notes arrived")
        screenshot("profile")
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

        let signature = app.staticTexts["signature"]
        XCTAssertTrue(signature.waitForExistence(timeout: 10))
        let accepted = app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'accepted'")).firstMatch
        XCTAssertTrue(accepted.waitForExistence(timeout: patient), "no relay accepted the note")
        XCTAssertNotEqual(signature.label, "unsigned")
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
}
