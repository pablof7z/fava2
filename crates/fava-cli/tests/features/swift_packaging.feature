Feature: Feature-selected UniFFI Swift packaging
  fava-cli swift generates UniFFI Swift bindings for whichever projected crates the app's
  native library links, applies each crate's uniffi.toml options, bundles only the linked
  crates' own swift/*.swift files into one Fava Swift package, and rejects unprojected
  libraries or colliding Swift file names.

  # FR-004, FR-005: 7800/transcript^10, ^19 (2026-06-29), 17541/transcript^170, ^372, ^491 (2026-08-11), 17541/transcript^10416 (2026-08-12), 49124/transcript^368 (2026-11-06)
  @FR-004 @FR-005
  Scenario: Packaging feature-selected crates emits one Fava Swift package with only linked crates' Swift
    Given a consumer native crate "app-native" with staticlib "app_native"
    And workspace crate "fava-profile" has Swift file "FavaProfile.swift" and is linked with UniFFI function "packageProfile"
    And workspace crate "fava-profile" has uniffi.toml hiding "packageProfile" as a package function and omitting argument labels
    And workspace crate "fava-unused" has Swift file "Unused.swift" with its uniffi feature enabled in workspace metadata but is not linked
    And an existing Swift package at "out"
    When fava-cli swift packages the crate directory to "out" for target "aarch64-apple-darwin"
    Then fava-cli succeeds
    And output "Package.swift" defines package "Fava" with Swift 5 "FavaGenerated", Swift 6 "Fava", and binary target "FavaFFI.xcframework"
    And output "Sources/Fava/Exports.swift" re-exports "FavaGenerated"
    And output "Sources/Fava" contains "FavaProfile.swift" and excludes "Unused.swift"
    And generated "Sources/FavaGenerated/fava_profile.swift" declares "package func packageProfile(_ value: String)" and not "public func packageProfile"
    And output temporary "headers" directory was cleaned up

  # FR-004: 17541/transcript^372, ^491 (2026-08-11), 49124/transcript^368 (2026-11-06)
  @FR-004
  Scenario: Built static library with no projected UniFFI crates is rejected
    Given a consumer native crate "app-native" with staticlib "app_native" linking no projected UniFFI crates
    And an existing Swift package at "out"
    When fava-cli swift packages the crate directory to "out" for target "aarch64-apple-darwin"
    Then fava-cli fails with message containing "No UniFFI metadata found"
    And the previous Swift package is still present

  # FR-005: 17541/transcript^10416 (2026-08-12)
  @FR-005
  Scenario: Colliding Swift file names across linked crates are rejected
    Given a consumer native crate "app-native" with staticlib "app_native"
    And workspace crate "crate-a" has Swift file "Shared.swift" and is linked with UniFFI function "alpha"
    And workspace crate "crate-b" has Swift file "Shared.swift" and is linked with UniFFI function "beta"
    When fava-cli swift packages the crate directory to "out" for target "aarch64-apple-darwin"
    Then fava-cli fails with message containing "are both named Shared.swift"
