import XCTest
import UIKit

final class FavaGroupsUITests: XCTestCase {
    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    @MainActor
    func testConnectionRequiresAValidRelayAndGroup() {
        let app = XCUIApplication()
        app.launchEnvironment["FAVA_GROUP_RELAY"] = ""
        app.launchEnvironment["FAVA_GROUP_ID"] = ""
        app.launch()

        let open = app.buttons["Open Group"]
        XCTAssertTrue(open.waitForExistence(timeout: 10))
        XCTAssertFalse(open.isEnabled)

        let relay = app.textFields["relay-url"]
        relay.tap()
        relay.typeText("not-a-relay")
        XCTAssertFalse(open.isEnabled)

        let group = app.textFields["group-id"]
        group.tap()
        group.typeText("example")
        XCTAssertTrue(open.isEnabled)
        open.tap()
        XCTAssertTrue(app.staticTexts["connection-error"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.navigationBars["Groups"].exists)
    }

    @MainActor
    func testReadPostAndReceiveLiveThenRelaunch() throws {
        let fixture = try Fixture()
        let app = fixture.app()
        app.launch()
        assertSeedLoaded(in: app, fixture: fixture)
        assertAccount(in: app, expected: fixture.publicKey)

        app.buttons["new-message"].tap()
        let post = app.buttons["submit-publication"]
        XCTAssertTrue(post.waitForExistence(timeout: 5))
        XCTAssertFalse(post.isEnabled)
        let field = app.descendants(matching: .any)["message-input"].firstMatch
        field.tap()
        field.typeText(" ")
        XCTAssertFalse(post.isEnabled)
        field.typeText(fixture.appMessage)
        XCTAssertTrue(post.isEnabled)
        post.tap()
        XCTAssertTrue(app.staticTexts["publication-accepted"].waitForExistence(timeout: 25))
        attach(app, named: "Relay accepted the iPhone message")
        app.buttons["Done"].tap()

        XCTAssertTrue(message(fixture.appMessage, in: app).waitForExistence(timeout: 10))
        // The host emits this exact message only after its independent nak client has
        // verified the iPhone event. The app remains running with its original feed.
        XCTAssertTrue(message(fixture.nakMessage, in: app).waitForExistence(timeout: 60))
        attach(app, named: "Group after the live nak round trip")

        app.terminate()
        app.launchEnvironment.removeValue(forKey: "FAVA_GROUP_SIGNER")
        app.launch()
        XCTAssertTrue(app.navigationBars[fixture.title].waitForExistence(timeout: 25))
        XCTAssertTrue(message(fixture.nakMessage, in: app).waitForExistence(timeout: 15))
        assertAccount(in: app, expected: fixture.publicKey)
    }

    @MainActor
    func testNonmemberPostIsRefusedThenJoinIsAccepted() throws {
        let fixture = try Fixture()
        guard let outsider = ProcessInfo.processInfo.environment["FAVA_GROUP_OUTSIDER_SIGNER"] else {
            throw XCTSkip("Requires a disposable nonmember signer.")
        }
        let app = fixture.app(signer: outsider)
        app.launch()
        assertSeedLoaded(in: app, fixture: fixture)
        post("Nonmember proof \(fixture.run)", in: app)
        XCTAssertTrue(app.staticTexts["publication-rejected"].waitForExistence(timeout: 25))
        let delivery = app.staticTexts["relay-delivery"].firstMatch
        XCTAssertTrue(delivery.exists)
        XCTAssertTrue(delivery.label.contains(fixture.membershipRefusal), delivery.label)
        attach(app, named: "Relay refused the nonmember post")
        app.buttons["Done"].tap()

        app.buttons["group-actions"].tap()
        app.buttons["Join Group"].tap()
        XCTAssertTrue(app.navigationBars["Join Group"].waitForExistence(timeout: 5))
        if let invite = ProcessInfo.processInfo.environment["FAVA_GROUP_INVITE"], !invite.isEmpty {
            let code = app.textFields["invite-code"]
            code.tap()
            code.typeText(invite)
        }
        app.buttons["submit-publication"].tap()
        XCTAssertTrue(app.staticTexts["publication-accepted"].waitForExistence(timeout: 25))
        attach(app, named: "Relay accepted the join request")
        app.buttons["Done"].tap()

        let memberMessage = "Member proof \(fixture.run)"
        post(memberMessage, in: app)
        XCTAssertTrue(app.staticTexts["publication-accepted"].waitForExistence(timeout: 25))
        app.buttons["Done"].tap()
        XCTAssertTrue(message(memberMessage, in: app).waitForExistence(timeout: 10))
    }

    @MainActor
    func testGroupAtAccessibilityTypeSizeInDarkMode() throws {
        let fixture = try Fixture()
        let app = fixture.app()
        let device = XCUIDevice.shared
        let previousAppearance = device.appearance
        device.appearance = .dark
        defer { device.appearance = previousAppearance }
        app.launchArguments = [
            "-UIPreferredContentSizeCategoryName", UIContentSizeCategory.accessibilityMedium.rawValue,
        ]
        app.launch()
        XCTAssertTrue(app.staticTexts["group-message"].firstMatch.waitForExistence(timeout: 25))
        XCTAssertTrue(app.buttons["new-message"].isHittable)
        attach(app, named: "Group in Dark Mode at accessibility text size")
    }

    @MainActor
    private func post(_ message: String, in app: XCUIApplication) {
        app.buttons["new-message"].tap()
        let field = app.descendants(matching: .any)["message-input"].firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.tap()
        field.typeText(message)
        app.buttons["submit-publication"].tap()
    }

    @MainActor
    private func assertSeedLoaded(in app: XCUIApplication, fixture: Fixture) {
        XCTAssertTrue(app.navigationBars[fixture.title].waitForExistence(timeout: 25))
        XCTAssertTrue(message(fixture.seedMessage, in: app).waitForExistence(timeout: 15))
    }

    @MainActor
    private func message(_ text: String, in app: XCUIApplication) -> XCUIElement {
        app.staticTexts.matching(NSPredicate(format: "label == %@", text)).firstMatch
    }

    @MainActor
    private func assertAccount(in app: XCUIApplication, expected: String) {
        app.buttons["group-actions"].tap()
        app.buttons["Connection"].tap()
        let key = app.staticTexts["account-key"]
        XCTAssertTrue(key.waitForExistence(timeout: 5))
        XCTAssertEqual(key.label, expected)
        app.buttons["Done"].tap()
    }

    @MainActor
    private func attach(_ app: XCUIApplication, named name: String) {
        let attachment = XCTAttachment(screenshot: app.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }
}

private struct Fixture {
    let relay: String
    let group: String
    let title: String
    let seedMessage: String
    let signer: String
    let publicKey: String
    let run: String
    let membershipRefusal: String

    var appMessage: String { "iPhone proof \(run)" }
    var nakMessage: String { "nak proof \(run)" }

    init() throws {
        let environment = ProcessInfo.processInfo.environment
        func value(_ name: String) throws -> String {
            guard let value = environment[name], !value.isEmpty else {
                throw XCTSkip("Set \(name) in the UI test runner environment.")
            }
            return value
        }
        relay = try value("FAVA_GROUP_RELAY")
        group = try value("FAVA_GROUP_ID")
        title = try value("FAVA_GROUP_TITLE")
        seedMessage = try value("FAVA_GROUP_SEED")
        signer = try value("FAVA_GROUP_SIGNER")
        publicKey = try value("FAVA_GROUP_PUBKEY")
        run = try value("FAVA_GROUP_PROOF_TAG")
        membershipRefusal = environment["FAVA_GROUP_MEMBERSHIP_REFUSAL"] ?? "blocked: unknown member"
    }

    @MainActor
    func app(signer override: String? = nil) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchEnvironment["FAVA_GROUP_RELAY"] = relay
        app.launchEnvironment["FAVA_GROUP_ID"] = group
        app.launchEnvironment["FAVA_GROUP_SIGNER"] = override ?? signer
        app.launchEnvironment["FAVA_GROUP_TEST_RUN"] = UUID().uuidString
        return app
    }
}
