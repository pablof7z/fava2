Feature: Mentions in content
  content!("…{}…", mentions) writes each mention as a nostr: URI and EventBuilder::content adds the
  tags they need, each unless the draft already references it: a public key is nprofile1 and a p
  tag; a replaceable or addressable event is naddr1, a q tag with its coordinate and its author's p
  tag; any other event is nevent1 (id, author, kind), a q tag with its id, an empty relay hint and
  its author, and its author's p tag. No relay hints are written.

  Scenario: The user's sentence mentions a key, an article and a note
    Given the event article of kind 30023 by bob with the tags
      | ["d", "intro"] |
    And the event note of kind 1 by carol
    And an empty draft
    When the draft's content is "hello {}, checkout this article! {} and this nice event {}" with "alice, article, note"
    Then the draft's content, with each nostr: URI decoded, is "hello nprofile(alice), checkout this article! naddr(30023:bob:intro) and this nice event nevent(note by carol, kind 1)"
    And the draft's tags are
      | ["p", "{alice}"]                  |
      | ["q", "30023:{bob}:intro"]        |
      | ["p", "{bob}"]                    |
      | ["q", "{note.id}", "", "{carol}"] |
      | ["p", "{carol}"]                  |

  Scenario: A replaceable event is an naddr with an empty identifier
    Given the event relays of kind 10002 by bob
    And an empty draft
    When the draft's content is "see {}" with "relays"
    Then the draft's content, with each nostr: URI decoded, is "see naddr(10002:bob:)"
    And the draft's tags are
      | ["q", "10002:{bob}:"] |
      | ["p", "{bob}"]        |

  Scenario: A key mentioned who also wrote the mentioned event is tagged once
    Given the event note of kind 1 by alice
    And an empty draft
    When the draft's content is "{} and {}" with "alice, note"
    Then the draft's tags are
      | ["p", "{alice}"]                  |
      | ["q", "{note.id}", "", "{alice}"] |

  Scenario: A key already tagged keeps its row and gets no second one
    Given an empty draft
    When the draft appends the raw tags
      | ["p", "{alice}", "wss://alice.example"] |
    And the draft's content is "{} and {}" with "alice, alice"
    Then the draft's content, with each nostr: URI decoded, is "nprofile(alice) and nprofile(alice)"
    And the draft's tags are
      | ["p", "{alice}", "wss://alice.example"] |

  Scenario: Tags follow the order of the arguments, not the order of the placeholders in the text
    Given an empty draft
    When the draft's content is "{1} then {0}" with "alice, bob"
    Then the draft's content, with each nostr: URI decoded, is "nprofile(bob) then nprofile(alice)"
    And the draft's tags are
      | ["p", "{alice}"] |
      | ["p", "{bob}"]   |

  Scenario: Doubled braces are literal braces
    Given an empty draft
    When the draft's content is "{{literal}} {}" with "alice"
    Then the draft's content, with each nostr: URI decoded, is "{literal} nprofile(alice)"

  Scenario: An identifier too long for naddr fails with the NIP-19 error and leaves the draft as it was
    Given the event long of kind 30023 by bob with a d tag of 256 bytes
    And an empty draft
    When the draft's kind is set to 1
    And the draft's content is set to "before"
    And the draft's content is "see {}" with "long"
    Then the content fails with "NIP-19 TLV field exceeds 255 bytes"
    And the draft finalized for alice has kind 1 and content "before"
