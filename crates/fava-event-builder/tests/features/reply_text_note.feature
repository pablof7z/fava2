Feature: Replying to a text note
  EventBuilder::reply(&parent) for a kind 1 parent is a kind 1 draft with NIP-10 marked e tags and
  the p tags of the thread's authors. A reply to the root has one root e tag; any other reply has a
  root e tag, then a reply e tag. The root is the parent's own root-marked e row, else its reply-marked
  row, else its first e row not marked mention (the deprecated positional scheme; its fourth value
  is the root author when it is a public key), else the parent itself. The p tags
  are the parent's author, the root author when known, then each p tag of the parent with its relay
  hint, each once. Only readable rows count: an e row needs an event id as its first value, and ids
  and public keys are written in lowercase hex; a p row whose value is not a public key is not
  copied. Each table line is one tag as a JSON array.

  Scenario: A reply to the root note has a single root e tag and a p tag for its author
    Given the event root of kind 1 by alice
    When the draft replies to the event root
    Then the draft's tags are
      | ["e", "{root.id}", "", "root", "{alice}"] |
      | ["p", "{alice}"]                          |

  Scenario: A reply to a root note copies the p tags of that note after its author
    Given the event root of kind 1 by alice with the tags
      | ["p", "{bob}"]                                |
      | ["p", "{carol}", "wss://carol.example"]       |
      | ["p", "{alice}"]                              |
    When the draft replies to the event root
    Then the draft's tags are
      | ["e", "{root.id}", "", "root", "{alice}"] |
      | ["p", "{alice}"]                          |
      | ["p", "{bob}"]                            |
      | ["p", "{carol}", "wss://carol.example"]   |

  Scenario: A reply to a reply keeps the root with its relay hint and author, then marks the parent
    Given the event root of kind 1 by alice
    And the event first of kind 1 by bob with the tags
      | ["e", "{root.id}", "wss://relay.example", "root", "{alice}"] |
      | ["p", "{alice}"]                                             |
    When the draft replies to the event first
    Then the draft's tags are
      | ["e", "{root.id}", "wss://relay.example", "root", "{alice}"] |
      | ["e", "{first.id}", "", "reply", "{bob}"]                    |
      | ["p", "{bob}"]                                               |
      | ["p", "{alice}"]                                             |

  Scenario: A root row without an author is copied without one
    Given the event root of kind 1 by alice
    And the event first of kind 1 by bob with the tags
      | ["e", "{root.id}", "", "root"] |
      | ["p", "{alice}"]               |
    When the draft replies to the event first
    Then the draft's tags are
      | ["e", "{root.id}", "", "root"]            |
      | ["e", "{first.id}", "", "reply", "{bob}"] |
      | ["p", "{bob}"]                            |
      | ["p", "{alice}"]                          |

  Scenario: The root author and the parent's p tags are all tagged once, parent's order kept
    Given the event root of kind 1 by alice
    And the event first of kind 1 by bob with the tags
      | ["e", "{root.id}", "", "root", "{alice}"] |
      | ["p", "{carol}", "wss://carol.example"]   |
      | ["p", "{bob}"]                            |
      | ["p", "{carol}"]                          |
    When the draft replies to the event first
    Then the draft's tags are
      | ["e", "{root.id}", "", "root", "{alice}"] |
      | ["e", "{first.id}", "", "reply", "{bob}"] |
      | ["p", "{bob}"]                            |
      | ["p", "{alice}"]                          |
      | ["p", "{carol}", "wss://carol.example"]   |

  Scenario: A parent with a reply marker and no root marker names the root through that row
    Given the event root of kind 1 by alice
    And the event first of kind 1 by bob with the tags
      | ["e", "{root.id}", "wss://relay.example", "reply", "{alice}"] |
      | ["p", "{alice}"]                                              |
    When the draft replies to the event first
    Then the draft's tags are
      | ["e", "{root.id}", "wss://relay.example", "root", "{alice}"] |
      | ["e", "{first.id}", "", "reply", "{bob}"]                    |
      | ["p", "{bob}"]                                               |
      | ["p", "{alice}"]                                             |

  Scenario: A root marker wins over a reply marker
    Given the event root of kind 1 by alice
    And the event middle of kind 1 by carol
    And the event first of kind 1 by bob with the tags
      | ["e", "{middle.id}", "", "reply", "{carol}"] |
      | ["e", "{root.id}", "", "root", "{alice}"]    |
    When the draft replies to the event first
    Then the draft's tags are
      | ["e", "{root.id}", "", "root", "{alice}"] |
      | ["e", "{first.id}", "", "reply", "{bob}"] |
      | ["p", "{bob}"]                            |
      | ["p", "{alice}"]                          |

  Scenario: A positional parent names its first e row as the root, without an author
    Given the event root of kind 1 by alice
    And the event mention of kind 1 by dave
    And the event first of kind 1 by bob with the tags
      | ["e", "{root.id}", "wss://relay.example"] |
      | ["e", "{mention.id}"]                     |
      | ["p", "{alice}"]                          |
    When the draft replies to the event first
    Then the draft's tags are
      | ["e", "{root.id}", "wss://relay.example", "root"] |
      | ["e", "{first.id}", "", "reply", "{bob}"]         |
      | ["p", "{bob}"]                                    |
      | ["p", "{alice}"]                                  |

  Scenario: An unmarked e row whose fourth value is a public key gives the root that author
    Given the event root of kind 1 by alice
    And the event first of kind 1 by bob with the tags
      | ["e", "{root.id}", "", "{alice}"] |
    When the draft replies to the event first
    Then the draft's tags are
      | ["e", "{root.id}", "", "root", "{alice}"] |
      | ["e", "{first.id}", "", "reply", "{bob}"] |
      | ["p", "{bob}"]                            |
      | ["p", "{alice}"]                          |

  Scenario: An unmarked e row whose fourth value is not a public key gives the root no author
    Given the event root of kind 1 by alice
    And the event first of kind 1 by bob with the tags
      | ["e", "{root.id}", "", "junk"] |
    When the draft replies to the event first
    Then the draft's tags are
      | ["e", "{root.id}", "", "root"]            |
      | ["e", "{first.id}", "", "reply", "{bob}"] |
      | ["p", "{bob}"]                            |

  Scenario: A row marked mention is skipped by the positional fallback
    Given the event root of kind 1 by alice
    And the event mention of kind 1 by dave
    And the event first of kind 1 by bob with the tags
      | ["e", "{mention.id}", "", "mention"] |
      | ["e", "{root.id}", "wss://relay.example"] |
    When the draft replies to the event first
    Then the draft's tags are
      | ["e", "{root.id}", "wss://relay.example", "root"] |
      | ["e", "{first.id}", "", "reply", "{bob}"]         |
      | ["p", "{bob}"]                                    |

  Scenario: A parent with only mention rows is the root
    Given the event mention of kind 1 by dave
    And the event first of kind 1 by bob with the tags
      | ["e", "{mention.id}", "wss://relay.example", "mention"] |
    When the draft replies to the event first
    Then the draft's tags are
      | ["e", "{first.id}", "", "root", "{bob}"] |
      | ["p", "{bob}"]                           |

  Scenario: A reply stays a draft whose content and creation time are set afterwards
    Given the event root of kind 1 by alice
    When the draft replies to the event root
    And the draft's content is set to "hi"
    And the draft's creation time is set to 5000
    Then the draft finalized for bob has kind 1 and content "hi"
    And the finalized event has the creation time 5000
    And the draft's tags are
      | ["e", "{root.id}", "", "root", "{alice}"] |
      | ["p", "{alice}"]                          |

  Scenario: Setting a kind afterwards replaces the kind and leaves the tags
    Given the event root of kind 1 by alice
    When the draft replies to the event root
    And the draft's kind is set to 7
    Then the draft finalized for bob has kind 7 and content ""
    And the draft's tags are
      | ["e", "{root.id}", "", "root", "{alice}"] |
      | ["p", "{alice}"]                          |

  Scenario: A bare e row before a usable positional row does not hide it
    Given the event root of kind 1 by alice
    And the event first of kind 1 by bob with the tags
      | ["e"]                                     |
      | ["e", "not an id"]                        |
      | ["e", "{root.id}", "wss://relay.example"] |
    When the draft replies to the event first
    Then the draft's tags are
      | ["e", "{root.id}", "wss://relay.example", "root"] |
      | ["e", "{first.id}", "", "reply", "{bob}"]         |
      | ["p", "{bob}"]                                    |

  Scenario: A root-marked row without an id is skipped for the next usable row
    Given the event root of kind 1 by alice
    And the event first of kind 1 by bob with the tags
      | ["e", "", "", "root", "{alice}"]           |
      | ["e", "{root.id}", "", "reply", "{alice}"] |
    When the draft replies to the event first
    Then the draft's tags are
      | ["e", "{root.id}", "", "root", "{alice}"] |
      | ["e", "{first.id}", "", "reply", "{bob}"] |
      | ["p", "{bob}"]                            |
      | ["p", "{alice}"]                          |

  Scenario: An uppercase root id and author are written in lowercase and tag the author once
    Given the event root of kind 1 by erin
    And the event first of kind 1 by bob with the tags
      | ["e", "{root.ID}", "", "root", "{erin.upper}"] |
      | ["p", "{erin.upper}"]                          |
      | ["p", "{erin}"]                                |
    When the draft replies to the event first
    Then the draft's tags are
      | ["e", "{root.id}", "", "root", "{erin}"]  |
      | ["e", "{first.id}", "", "reply", "{bob}"] |
      | ["p", "{bob}"]                            |
      | ["p", "{erin}"]                           |

  Scenario: A marked row whose author is not a public key gives the root no author
    Given the event root of kind 1 by alice
    And the event first of kind 1 by bob with the tags
      | ["e", "{root.id}", "", "root", "junk"] |
    When the draft replies to the event first
    Then the draft's tags are
      | ["e", "{root.id}", "", "root"]            |
      | ["e", "{first.id}", "", "reply", "{bob}"] |
      | ["p", "{bob}"]                            |

  Scenario: The parent's p rows that are not public keys are not copied
    Given the event root of kind 1 by alice with the tags
      | ["p"]                            |
      | ["p", "junk", "wss://x.example"] |
      | ["p", "{carol}"]                 |
    When the draft replies to the event root
    Then the draft's tags are
      | ["e", "{root.id}", "", "root", "{alice}"] |
      | ["p", "{alice}"]                          |
      | ["p", "{carol}"]                          |

  Scenario: The parent event is left as it was
    Given the event root of kind 1 by alice
    And the event first of kind 1 by bob with the tags
      | ["e", "{root.ID}", "", "root", "{erin.upper}"] |
      | ["p", "junk"]                                  |
    When the draft replies to the event first
    Then the event first has the tags
      | ["e", "{root.ID}", "", "root", "{erin.upper}"] |
      | ["p", "junk"]                                  |
