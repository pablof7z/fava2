Feature: Tagging an event
  tag_event adds, in this order and each only if the draft does not already reference it, an a tag
  for a replaceable or addressable event, an e tag that carries the author after an empty relay
  hint slot, and a p tag for the author. `tag`, `add_tags` and `EventBuilder::try_from` keep every row they
  are given, duplicates included. Each table line is one tag as a JSON array.

  Scenario: A regular event gets an e tag and a p tag for its author
    Given an empty draft
    And the event note of kind 1 by alice
    When the draft tags the event note
    Then the draft's tags are
      | ["e", "{note.id}", "", "{alice}"] |
      | ["p", "{alice}"]                  |

  Scenario: A replaceable event also gets an a tag with an empty identifier
    Given an empty draft
    And the event relays of kind 10002 by alice
    When the draft tags the event relays
    Then the draft's tags are
      | ["a", "10002:{alice}:"]             |
      | ["e", "{relays.id}", "", "{alice}"] |
      | ["p", "{alice}"]                    |

  Scenario: An addressable event also gets an a tag with its d tag
    Given an empty draft
    And the event article of kind 30023 by alice with the tags
      | ["d", "my-article"] |
    When the draft tags the event article
    Then the draft's tags are
      | ["a", "30023:{alice}:my-article"]    |
      | ["e", "{article.id}", "", "{alice}"] |
      | ["p", "{alice}"]                     |

  Scenario: An ephemeral event gets an e tag and a p tag only
    Given an empty draft
    And the event ping of kind 20001 by alice
    When the draft tags the event ping
    Then the draft's tags are
      | ["e", "{ping.id}", "", "{alice}"] |
      | ["p", "{alice}"]                  |

  Scenario: Tagging the same event twice adds its tags once
    Given an empty draft
    And the event article of kind 30023 by alice with the tags
      | ["d", "my-article"] |
    When the draft tags the event article
    And the draft tags the event article
    Then the draft's tags are
      | ["a", "30023:{alice}:my-article"]    |
      | ["e", "{article.id}", "", "{alice}"] |
      | ["p", "{alice}"]                     |

  Scenario: An author who is already p-tagged is not tagged again
    Given an empty draft
    And the event note of kind 1 by alice
    When the draft tags the pubkey alice
    And the draft tags the event note
    Then the draft's tags are
      | ["p", "{alice}"]                  |
      | ["e", "{note.id}", "", "{alice}"] |

  Scenario: Events by different authors each tag their own author
    Given an empty draft
    And the event note of kind 1 by alice
    And the event answer of kind 1 by bob
    When the draft tags the event note
    And the draft tags the event answer
    Then the draft's tags are
      | ["e", "{note.id}", "", "{alice}"] |
      | ["p", "{alice}"]                  |
      | ["e", "{answer.id}", "", "{bob}"] |
      | ["p", "{bob}"]                    |

  Scenario: A raw duplicate after tag_event is kept as written
    Given an empty draft
    And the event note of kind 1 by alice
    When the draft tags the event note
    And the draft appends the raw tags
      | ["e", "{note.id}"] |
    Then the draft's tags are
      | ["e", "{note.id}", "", "{alice}"] |
      | ["p", "{alice}"]                  |
      | ["e", "{note.id}"]                |

  Scenario: An e tag already in the draft is not added again, the other tags still are
    Given an empty draft
    And the event article of kind 30023 by alice with the tags
      | ["d", "my-article"] |
    When the draft appends the raw tags
      | ["e", "{article.id}"] |
    And the draft tags the event article
    Then the draft's tags are
      | ["e", "{article.id}"]             |
      | ["a", "30023:{alice}:my-article"] |
      | ["p", "{alice}"]                  |
