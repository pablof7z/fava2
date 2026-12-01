Feature: Resolving the display name to show
  Profile::name_to_show() selects display_name, falls back to name when display_name is
  absent or blank, and returns nothing when neither has text so the app draws its own placeholder.

  # FR-006: 9306/transcript^2, ^5, ^11 (2026-05-25)
  @FR-006
  Scenario: Display name is preferred over name when both are present
    Given a new empty profile
    When the profile sets name to "pablo"
    And the profile sets display_name to "Pablo F"
    Then name_to_show returns "Pablo F"

  # FR-006: 9306/transcript^2, ^5, ^11 (2026-05-25)
  @FR-006
  Scenario: Falls back to name when display_name is blank
    Given a new empty profile
    When the profile sets name to "pablo"
    And the profile sets display_name to "   "
    Then name_to_show returns "pablo"

  # FR-006: 9306/transcript^5, ^11 (2026-05-25), 10984/transcript^1 (2026-05-28)
  @FR-006
  Scenario: Returns nothing when neither display_name nor name has text
    Given a new empty profile
    Then name_to_show returns nothing
