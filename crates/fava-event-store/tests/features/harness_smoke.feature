Feature: BDD harness smoke
  Proves the Gherkin runner executes under Cargo and Bazel. Specifies no product behavior.

  Scenario: the runner executes a scenario
    Given actor "alice"
    When she signs a note "hello"
    Then the note verifies and has content "hello"
