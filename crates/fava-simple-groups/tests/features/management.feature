Feature: Managing a simple group
  Management drafts express NIP-29 actions. The publishing session and the relay's authorization
  policy determine who may carry them out.

  Background:
    Given a simple group pizza

  Scenario: Assigning a member several roles
    When I prepare its put-user draft
    Then its event kind is 9000
    And its rows are
      | ["h", "pizza"] |
      | ["p", "{bob}", "moderator", "gardener"] |

  Scenario: Removing a member
    When I prepare its remove-user draft
    Then its event kind is 9001
    And its rows are
      | ["h", "pizza"] |
      | ["p", "{bob}"] |

  Scenario: Setting metadata
    When I prepare its edit-metadata draft
    Then its event kind is 9002
    And its rows are
      | ["h", "pizza"] |
      | ["name", "Pizza Lovers"] |

  Scenario: Editing metadata keeps unknown rows and child order
    Given the metadata has an unknown row and ordered children
    Then its event kind is 9002
    And its rows are
      | ["h", "pizza"] |
      | ["child", "second"] |
      | ["x", "keep"] |
      | ["child", "first"] |
      | ["name", "New name"] |

  Scenario: Deleting an event
    When I prepare its delete-event draft
    Then its event kind is 9005
    And its rows are
      | ["h", "pizza"] |
      | ["e", "{event}"] |

  Scenario: Creating a group
    When I prepare its create-group draft
    Then its event kind is 9007
    And its rows are
      | ["h", "pizza"] |

  Scenario: Deleting a group
    When I prepare its delete-group draft
    Then its event kind is 9008
    And its rows are
      | ["h", "pizza"] |

  Scenario: Creating an invite code
    When I prepare its create-invite draft
    Then its event kind is 9009
    And its rows are
      | ["h", "pizza"] |
      | ["code", "welcome"] |

  Scenario: Replacing the pin list in display order
    When I prepare its update-pin-list draft
    Then its event kind is 9010
    And its rows are
      | ["h", "pizza"] |
      | ["e", "{event}"] |
      | ["a", "{address}"] |

  Scenario: Clearing the pin list
    When I prepare its clear-pins draft
    Then its event kind is 9010
    And its rows are
      | ["h", "pizza"] |

  Scenario: Asking to join
    When I prepare its join draft
    Then its event kind is 9021
    And its rows are
      | ["h", "pizza"] |

  Scenario: Asking to join with an invite code
    When I prepare its join-with-code draft
    Then its event kind is 9021
    And its rows are
      | ["h", "pizza"] |
      | ["code", "welcome"] |

  Scenario: Asking to leave
    When I prepare its leave draft
    Then its event kind is 9022
    And its rows are
      | ["h", "pizza"] |
