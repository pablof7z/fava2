Feature: Tagging a public key
  tag_pubkey adds a p tag unless the draft already references that key. `tag`, `add_tags` and
  `EventBuilder::try_from` keep every row they are given, duplicates included. Each table line is one
  tag as a JSON array.

  Scenario: Tagging the same key twice adds one p tag
    Given an empty draft
    When the draft tags the pubkey alice
    And the draft tags the pubkey alice
    Then the draft's tags are
      | ["p", "{alice}"] |

  Scenario: A raw p tag already references the key
    Given an empty draft
    When the draft appends the raw tags
      | ["p", "{alice}"] |
    And the draft tags the pubkey alice
    Then the draft's tags are
      | ["p", "{alice}"] |

  Scenario: Raw tags are kept verbatim after tag_pubkey
    Given an empty draft
    When the draft tags the pubkey alice
    And the draft appends the raw tags
      | ["p", "{alice}"] |
    Then the draft's tags are
      | ["p", "{alice}"] |
      | ["p", "{alice}"] |

  Scenario: A duplicate p row loaded from JSON is kept
    Given a draft loaded from JSON with the tags
      | ["p", "{alice}"] |
      | ["p", "{alice}"] |
    Then the draft's tags are
      | ["p", "{alice}"] |
      | ["p", "{alice}"] |

  Scenario: A p row loaded from JSON already references the key
    Given a draft loaded from JSON with the tags
      | ["p", "{alice}"] |
    When the draft tags the pubkey alice
    Then the draft's tags are
      | ["p", "{alice}"] |

  Scenario: Different keys each get a p tag, in call order
    Given an empty draft
    When the draft tags the pubkey bob
    And the draft tags the pubkey alice
    Then the draft's tags are
      | ["p", "{bob}"]   |
      | ["p", "{alice}"] |

  Scenario: An existing p row with a relay hint is left unchanged
    Given an empty draft
    When the draft appends the raw tags
      | ["p", "{alice}", "wss://relay.example"] |
    And the draft tags the pubkey alice
    Then the draft's tags are
      | ["p", "{alice}", "wss://relay.example"] |

  Scenario: Another tag name with the same value does not reference the key
    Given an empty draft
    When the draft appends the raw tags
      | ["P", "{alice}"] |
    And the draft tags the pubkey alice
    Then the draft's tags are
      | ["P", "{alice}"] |
      | ["p", "{alice}"] |
