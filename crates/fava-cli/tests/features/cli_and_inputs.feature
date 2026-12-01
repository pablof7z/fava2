Feature: fava-cli swift CLI inputs, targets, and Xcode toolchain isolation
  fava-cli is a standalone Rust CLI that accepts a consumer app's native Cargo crate
  (directory or Cargo.toml), validates its manifest and staticlib target, resolves a full
  Xcode developer directory without Bazel C-toolchain env leaks, and builds release static
  libraries with panic = "abort".

  # FR-001, FR-003, FR-004: 17541/transcript^10416 (2026-08-12), 17736/transcript^40929 (2026-08-15), 50726/transcript^980 (2026-11-06)
  @FR-001 @FR-003 @FR-004
  Scenario: Default targets build for iOS device and simulator in release with panic abort
    Given a consumer native crate "app-native" with staticlib "app_native" linking projected crate "fava-primitives"
    When fava-cli swift packages the crate directory to "out" with default targets
    Then fava-cli succeeds
    And Cargo built the targets "aarch64-apple-ios" and "aarch64-apple-ios-sim" in release mode with panic abort
    And xcodebuild received both target static libraries and a module map declaring "fava_primitivesFFI"

  # FR-001, FR-002, FR-003: 50726/transcript^980 (2026-11-06), 49124/transcript^368 (2026-11-06)
  @FR-001 @FR-002 @FR-003
  Scenario: Accepting a direct Cargo.toml path with a custom target
    Given a consumer native crate "app-native" with staticlib "app_native" linking projected crate "fava-primitives"
    When fava-cli swift packages the crate manifest to "out" for target "aarch64-apple-darwin"
    Then fava-cli succeeds
    And Cargo built only the target "aarch64-apple-darwin" in release mode with panic abort

  # FR-002: 50726/transcript^980 (2026-11-06)
  @FR-002
  Scenario: Missing native crate manifest is rejected
    When fava-cli swift packages a missing path "does-not-exist" to "out"
    Then fava-cli fails with message containing "does not exist"

  # FR-002: 50726/transcript^980 (2026-11-06)
  @FR-002
  Scenario: Virtual workspace manifest without a root package is rejected
    Given a virtual workspace manifest "workspace-only"
    When fava-cli swift packages the crate directory to "out" for target "aarch64-apple-darwin"
    Then fava-cli fails with message containing "is not a package manifest"

  # FR-002: 50726/transcript^980 (2026-11-06)
  @FR-002
  Scenario: Native crate without a staticlib target is rejected
    Given a consumer native crate "lib-only" with no staticlib target
    When fava-cli swift packages the crate directory to "out" for target "aarch64-apple-darwin"
    Then fava-cli fails with message containing "has no staticlib"

  # FR-006: 50726/transcript^588, ^980 (2026-11-06)
  @FR-006
  Scenario: Command Line Tools DEVELOPER_DIR falls back to Xcode and clears Bazel C toolchain env
    Given a consumer native crate "app-native" with staticlib "app_native" linking projected crate "fava-primitives"
    And DEVELOPER_DIR points to Command Line Tools without xcodebuild while xcode-select points to Xcode
    And CC, CXX, and SDKROOT are set in the environment
    When fava-cli swift packages the crate directory to "out" for target "aarch64-apple-darwin"
    Then fava-cli succeeds
    And Cargo and xcodebuild ran with DEVELOPER_DIR set to Xcode and without CC, CXX, or SDKROOT

  # FR-006: 50726/transcript^588, ^980 (2026-11-06)
  @FR-006
  Scenario: Missing Xcode fails with an actionable error
    Given a consumer native crate "app-native" with staticlib "app_native" linking projected crate "fava-primitives"
    And neither DEVELOPER_DIR nor xcode-select contains xcodebuild
    When fava-cli swift packages the crate directory to "out" for target "aarch64-apple-darwin"
    Then fava-cli fails with message containing "no Xcode found"
