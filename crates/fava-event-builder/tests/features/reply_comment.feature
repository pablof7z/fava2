Feature: Replying to an event that is not a text note
  EventBuilder::reply(&parent) for a parent that is not kind 1 is a kind 1111 NIP-22 comment. The
  uppercase tags name the root scope and the lowercase tags name the parent. When the parent is a
  comment with a readable E, A or I tag, its readable E, A, I, K and P tags are the root scope, in its
  order: E needs an event id, A a coordinate and P a public key, written in canonical form, and I
  and K need a non-empty value. An E tag keeps its id and hint and, when its fourth value is a
  public key, that author in canonical form; nothing after it is kept. The later values of the
  other tags are kept as written, and unreadable tags are skipped.
  Any other parent is the root: A for a replaceable or addressable event, else E, then K
  and P. The parent group is a (replaceable or addressable only), e, k and p. Uppercase and
  lowercase names are different references. Each table line is one tag as a JSON array.

  Scenario: A comment on an addressable article uses the coordinate for the root and the parent
    Given the event article of kind 30023 by alice with the tags
      | ["d", "post"] |
    When the draft replies to the event article
    Then the draft's tags are
      | ["A", "30023:{alice}:post"]               |
      | ["K", "30023"]                            |
      | ["P", "{alice}"]                          |
      | ["a", "30023:{alice}:post"]               |
      | ["e", "{article.id}", "", "{alice}"]      |
      | ["k", "30023"]                            |
      | ["p", "{alice}"]                          |
    And the draft finalized for bob has kind 1111 and content ""

  Scenario: A comment on a replaceable event has an empty d identifier in its coordinates
    Given the event relays of kind 10002 by alice
    When the draft replies to the event relays
    Then the draft's tags are
      | ["A", "10002:{alice}:"]                |
      | ["K", "10002"]                         |
      | ["P", "{alice}"]                       |
      | ["a", "10002:{alice}:"]                |
      | ["e", "{relays.id}", "", "{alice}"]    |
      | ["k", "10002"]                         |
      | ["p", "{alice}"]                       |

  Scenario: A comment on a regular event uses E for the root and no coordinate
    Given the event file of kind 1063 by alice
    When the draft replies to the event file
    Then the draft's tags are
      | ["E", "{file.id}", "", "{alice}"] |
      | ["K", "1063"]                     |
      | ["P", "{alice}"]                  |
      | ["e", "{file.id}", "", "{alice}"] |
      | ["k", "1063"]                     |
      | ["p", "{alice}"]                  |

  Scenario: A comment on an ephemeral event has no coordinate
    Given the event ping of kind 20001 by alice
    When the draft replies to the event ping
    Then the draft's tags are
      | ["E", "{ping.id}", "", "{alice}"] |
      | ["K", "20001"]                    |
      | ["P", "{alice}"]                  |
      | ["e", "{ping.id}", "", "{alice}"] |
      | ["k", "20001"]                    |
      | ["p", "{alice}"]                  |

  Scenario: A reply to a comment copies the root tags as written and tags the comment as the parent
    Given the event article of kind 30023 by alice with the tags
      | ["d", "post"] |
    And the event first of kind 1111 by bob with the tags
      | ["P", "{alice}", "wss://alice.example"]                     |
      | ["A", "30023:{alice}:post", "wss://relay.example"]          |
      | ["K", "30023"]                                              |
      | ["a", "30023:{alice}:post", "wss://relay.example"]          |
      | ["e", "{article.id}", "wss://relay.example", "{alice}"]     |
      | ["k", "30023"]                                              |
      | ["p", "{alice}", "wss://alice.example"]                     |
      | ["p", "{carol}"]                                            |
    When the draft replies to the event first
    Then the draft's tags are
      | ["P", "{alice}", "wss://alice.example"]            |
      | ["A", "30023:{alice}:post", "wss://relay.example"] |
      | ["K", "30023"]                                     |
      | ["e", "{first.id}", "", "{bob}"]                   |
      | ["k", "1111"]                                      |
      | ["p", "{bob}"]                                     |
    And the draft finalized for carol has kind 1111 and content ""

  Scenario: A reply to a comment on a regular event copies its E root with the relay hint
    Given the event root of kind 1063 by alice
    And the event first of kind 1111 by bob with the tags
      | ["E", "{root.id}", "wss://relay.example", "{alice}"] |
      | ["K", "1063"]                                        |
      | ["P", "{alice}"]                                     |
      | ["e", "{root.id}", "wss://relay.example", "{alice}"] |
      | ["k", "1063"]                                        |
      | ["p", "{alice}"]                                     |
    When the draft replies to the event first
    Then the draft's tags are
      | ["E", "{root.id}", "wss://relay.example", "{alice}"] |
      | ["K", "1063"]                                        |
      | ["P", "{alice}"]                                     |
      | ["e", "{first.id}", "", "{bob}"]                     |
      | ["k", "1111"]                                        |
      | ["p", "{bob}"]                                       |

  Scenario: A reply to a comment by the root's author tags that author once in each scope
    Given the event article of kind 30023 by alice with the tags
      | ["d", "post"] |
    And the event first of kind 1111 by alice with the tags
      | ["A", "30023:{alice}:post"]          |
      | ["K", "30023"]                       |
      | ["P", "{alice}"]                     |
      | ["a", "30023:{alice}:post"]          |
      | ["e", "{article.id}", "", "{alice}"] |
      | ["k", "30023"]                       |
      | ["p", "{alice}"]                     |
    When the draft replies to the event first
    Then the draft's tags are
      | ["A", "30023:{alice}:post"]          |
      | ["K", "30023"]                       |
      | ["P", "{alice}"]                     |
      | ["e", "{first.id}", "", "{alice}"]   |
      | ["k", "1111"]                        |
      | ["p", "{alice}"]                     |

  Scenario: A reply to a comment on an external identifier copies its scope and adds no P
    Given the event first of kind 1111 by bob with the tags
      | ["I", "https://example.com/post"] |
      | ["K", "web"]                      |
      | ["i", "https://example.com/post"] |
      | ["k", "web"]                      |
    When the draft replies to the event first
    Then the draft's tags are
      | ["I", "https://example.com/post"] |
      | ["K", "web"]                      |
      | ["e", "{first.id}", "", "{bob}"]  |
      | ["k", "1111"]                     |
      | ["p", "{bob}"]                    |

  Scenario: A comment without root tags is an ordinary parent and becomes the root
    Given the event note of kind 1 by dave
    And the event first of kind 1111 by bob with the tags
      | ["e", "{note.id}", "", "{dave}"] |
      | ["k", "1"]                       |
      | ["p", "{dave}"]                  |
    When the draft replies to the event first
    Then the draft's tags are
      | ["E", "{first.id}", "", "{bob}"] |
      | ["K", "1111"]                    |
      | ["P", "{bob}"]                   |
      | ["e", "{first.id}", "", "{bob}"] |
      | ["k", "1111"]                    |
      | ["p", "{bob}"]                   |

  Scenario: Root tags on a parent that is not a comment are not copied
    Given the event file of kind 1063 by alice with the tags
      | ["p", "{bob}"]                          |
      | ["E", "{carol}", "", "{bob}"]           |
      | ["K", "1"]                              |
      | ["P", "{bob}"]                          |
    When the draft replies to the event file
    Then the draft's tags are
      | ["E", "{file.id}", "", "{alice}"] |
      | ["K", "1063"]                     |
      | ["P", "{alice}"]                  |
      | ["e", "{file.id}", "", "{alice}"] |
      | ["k", "1063"]                     |
      | ["p", "{alice}"]                  |

  Scenario: A kind 1 parent still gets a note with NIP-10 tags
    Given the event note of kind 1 by alice
    When the draft replies to the event note
    Then the draft's tags are
      | ["e", "{note.id}", "", "root", "{alice}"] |
      | ["p", "{alice}"]                          |
    And the draft finalized for bob has kind 1 and content ""

  Scenario: A comment stays a draft whose content and creation time are set afterwards
    Given the event file of kind 1063 by alice
    When the draft replies to the event file
    And the draft's content is set to "nice file"
    And the draft's creation time is set to 5000
    Then the draft finalized for bob has kind 1111 and content "nice file"
    And the finalized event has the creation time 5000

  Scenario: Root scope rows that cannot be read are not copied, the rest are written canonically
    Given the event article of kind 30023 by erin with the tags
      | ["d", "post"] |
    And the event first of kind 1111 by bob with the tags
      | ["E"]                                               |
      | ["A", "30023:{erin.upper}:post", "wss://r.example"] |
      | ["K", ""]                                           |
      | ["K", "30023"]                                      |
      | ["P", "{erin.upper}", "wss://erin.example"]         |
      | ["P", "{erin}"]                                     |
      | ["P", "junk"]                                       |
    When the draft replies to the event first
    Then the draft's tags are
      | ["A", "30023:{erin}:post", "wss://r.example"] |
      | ["K", "30023"]                                |
      | ["P", "{erin}", "wss://erin.example"]         |
      | ["e", "{first.id}", "", "{bob}"]              |
      | ["k", "1111"]                                 |
      | ["p", "{bob}"]                                |

  Scenario: An E root row's author is written canonically or dropped when it is not a key
    Given the event root of kind 1063 by alice
    And the event first of kind 1111 by bob with the tags
      | ["E", "{root.id}", "wss://a.example", "{erin.upper}"] |
      | ["K", "1063"]                                         |
    And the event second of kind 1111 by bob with the tags
      | ["E", "{root.id}", "wss://a.example", "junk", "extra"] |
      | ["K", "1063"]                                          |
    When the draft replies to the event first
    Then the draft's tags are
      | ["E", "{root.id}", "wss://a.example", "{erin}"] |
      | ["K", "1063"]                                   |
      | ["e", "{first.id}", "", "{bob}"]                |
      | ["k", "1111"]                                   |
      | ["p", "{bob}"]                                  |
    When the draft replies to the event second
    Then the draft's tags are
      | ["E", "{root.id}", "wss://a.example"] |
      | ["K", "1063"]                         |
      | ["e", "{second.id}", "", "{bob}"]     |
      | ["k", "1111"]                         |
      | ["p", "{bob}"]                        |

  Scenario: A comment whose only root rows cannot be read is an ordinary parent
    Given the event first of kind 1111 by bob with the tags
      | ["E"]            |
      | ["A", "junk"]    |
      | ["I", ""]        |
      | ["P", "{alice}"] |
    When the draft replies to the event first
    Then the draft's tags are
      | ["E", "{first.id}", "", "{bob}"] |
      | ["K", "1111"]                    |
      | ["P", "{bob}"]                   |
      | ["e", "{first.id}", "", "{bob}"] |
      | ["k", "1111"]                    |
      | ["p", "{bob}"]                   |

  Scenario: A malformed comment with duplicate E tags propagates only the first readable E tag
    Given the event root of kind 1063 by alice
    And the event other of kind 1063 by carol
    And the event first of kind 1111 by bob with the tags
      | ["E", "{root.id}", "wss://first.example", "{alice}"]  |
      | ["E", "{other.id}", "wss://other.example", "{carol}"] |
      | ["K", "1063"]                                         |
      | ["P", "{alice}"]                                      |
    When the draft replies to the event first
    Then the draft's tags are
      | ["E", "{root.id}", "wss://first.example", "{alice}"] |
      | ["K", "1063"]                                        |
      | ["P", "{alice}"]                                     |
      | ["e", "{first.id}", "", "{bob}"]                     |
      | ["k", "1111"]                                        |
      | ["p", "{bob}"]                                       |

  Scenario: A malformed comment with duplicate A tags propagates only the first readable A tag
    Given the event first of kind 1111 by bob with the tags
      | ["A", "30023:{alice}:first"] |
      | ["A", "30023:{carol}:other"] |
      | ["K", "30023"]               |
      | ["P", "{alice}"]             |
    When the draft replies to the event first
    Then the draft's tags are
      | ["A", "30023:{alice}:first"]     |
      | ["K", "30023"]                   |
      | ["P", "{alice}"]                 |
      | ["e", "{first.id}", "", "{bob}"] |
      | ["k", "1111"]                    |
      | ["p", "{bob}"]                   |

  Scenario: A malformed comment with duplicate I tags propagates only the first readable I tag
    Given the event first of kind 1111 by bob with the tags
      | ["I", "https://example.com/one"] |
      | ["I", "https://example.com/two"] |
      | ["K", "web"]                     |
    When the draft replies to the event first
    Then the draft's tags are
      | ["I", "https://example.com/one"] |
      | ["K", "web"]                     |
      | ["e", "{first.id}", "", "{bob}"] |
      | ["k", "1111"]                    |
      | ["p", "{bob}"]                   |

  Scenario: A malformed comment with duplicate K tags propagates only the first readable K tag
    Given the event root of kind 1063 by alice
    And the event first of kind 1111 by bob with the tags
      | ["E", "{root.id}", "", "{alice}"] |
      | ["K", "1063"]                     |
      | ["K", "30023"]                    |
      | ["P", "{alice}"]                  |
    When the draft replies to the event first
    Then the draft's tags are
      | ["E", "{root.id}", "", "{alice}"] |
      | ["K", "1063"]                     |
      | ["P", "{alice}"]                  |
      | ["e", "{first.id}", "", "{bob}"]  |
      | ["k", "1111"]                     |
      | ["p", "{bob}"]                    |

  Scenario: A malformed comment mixing E and I root tags keeps the first readable root family
    Given the event root of kind 1063 by alice
    And the event first of kind 1111 by bob with the tags
      | ["E", "{root.id}", "", "{alice}"] |
      | ["I", "https://example.com/post"] |
      | ["K", "1063"]                     |
    And the event second of kind 1111 by bob with the tags
      | ["I", "https://example.com/post"] |
      | ["E", "{root.id}", "", "{alice}"] |
      | ["A", "30023:{alice}:post"]       |
      | ["K", "web"]                      |
    When the draft replies to the event first
    Then the draft's tags are
      | ["E", "{root.id}", "", "{alice}"] |
      | ["K", "1063"]                     |
      | ["e", "{first.id}", "", "{bob}"]  |
      | ["k", "1111"]                     |
      | ["p", "{bob}"]                    |
    When the draft replies to the event second
    Then the draft's tags are
      | ["I", "https://example.com/post"] |
      | ["K", "web"]                      |
      | ["e", "{second.id}", "", "{bob}"] |
      | ["k", "1111"]                     |
      | ["p", "{bob}"]                    |

  Scenario: A malformed comment mixing A and I root tags keeps A and drops I
    Given the event first of kind 1111 by bob with the tags
      | ["A", "30023:{alice}:post"]       |
      | ["I", "https://example.com/post"] |
      | ["K", "30023"]                    |
      | ["P", "{alice}"]                  |
    When the draft replies to the event first
    Then the draft's tags are
      | ["A", "30023:{alice}:post"]      |
      | ["K", "30023"]                   |
      | ["P", "{alice}"]                 |
      | ["e", "{first.id}", "", "{bob}"] |
      | ["k", "1111"]                    |
      | ["p", "{bob}"]                   |

  Scenario: A comment with one A and one E preserves both in order and drops extra E, A, or I tags
    Given the event article of kind 30023 by alice with the tags
      | ["d", "post"] |
    And the event other of kind 30023 by carol with the tags
      | ["d", "other"] |
    And the event first of kind 1111 by bob with the tags
      | ["A", "30023:{alice}:post"]          |
      | ["E", "{article.id}", "", "{alice}"] |
      | ["E", "{other.id}", "", "{carol}"]   |
      | ["A", "30023:{carol}:other"]         |
      | ["I", "https://example.com/post"]    |
      | ["K", "30023"]                       |
      | ["P", "{alice}"]                     |
    When the draft replies to the event first
    Then the draft's tags are
      | ["A", "30023:{alice}:post"]          |
      | ["E", "{article.id}", "", "{alice}"] |
      | ["K", "30023"]                       |
      | ["P", "{alice}"]                     |
      | ["e", "{first.id}", "", "{bob}"]     |
      | ["k", "1111"]                        |
      | ["p", "{bob}"]                       |
