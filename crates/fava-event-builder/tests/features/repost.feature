Feature: Reposting an event
  EventBuilder::repost(&target) builds a NIP-18 repost draft: kind 6 for a kind 1 text note, or
  kind 16 for any other kind. It tags target through tag_event (a for replaceable or addressable
  targets, 4-cell e with empty relay hint and author, and p for target's author only), adds a k
  tag for non-kind-1 targets, and sets content to the serialized JSON of target unless target is
  unsigned or carries a NIP-70 protected tag (["-"]). It never copies thread tags or other p tags
  from target. Each table line is one tag as a JSON array.

  Scenario: Reposting a signed kind 1 text note produces kind 6 with JSON content and no k tag
    Given the signed event note of kind 1 by alice
    When the draft reposts the event note
    Then the draft's tags are
      | ["e", "{note.id}", "", "{alice}"] |
      | ["p", "{alice}"]                  |
    And the draft finalized for bob has kind 6 and the JSON of the event note

  Scenario: Reposting an addressable article produces kind 16 with 2-cell a, e, p, and k tags
    Given the signed event article of kind 30023 by alice with the tags
      | ["d", "post"] |
    When the draft reposts the event article
    Then the draft's tags are
      | ["a", "30023:{alice}:post"]          |
      | ["e", "{article.id}", "", "{alice}"] |
      | ["p", "{alice}"]                     |
      | ["k", "30023"]                       |
    And the draft finalized for bob has kind 16 and the JSON of the event article

  Scenario: Reposting a replaceable event includes an a tag with empty d identifier
    Given the signed event relays of kind 10002 by alice
    When the draft reposts the event relays
    Then the draft's tags are
      | ["a", "10002:{alice}:"]             |
      | ["e", "{relays.id}", "", "{alice}"] |
      | ["p", "{alice}"]                    |
      | ["k", "10002"]                      |
    And the draft finalized for bob has kind 16 and the JSON of the event relays

  Scenario: Reposting a regular non-kind-1 event produces kind 16 without an a tag
    Given the signed event file of kind 1063 by alice
    When the draft reposts the event file
    Then the draft's tags are
      | ["e", "{file.id}", "", "{alice}"] |
      | ["p", "{alice}"]                  |
      | ["k", "1063"]                     |
    And the draft finalized for bob has kind 16 and the JSON of the event file

  Scenario: Reposting an ephemeral event produces kind 16 without an a tag
    Given the signed event ping of kind 20001 by alice
    When the draft reposts the event ping
    Then the draft's tags are
      | ["e", "{ping.id}", "", "{alice}"] |
      | ["p", "{alice}"]                  |
      | ["k", "20001"]                    |
    And the draft finalized for bob has kind 16 and the JSON of the event ping

  Scenario: Reposting a kind 1 reply does not copy thread markers or other p tags
    Given the event root of kind 1 by alice
    And the signed event reply of kind 1 by bob with the tags
      | ["e", "{root.id}", "wss://relay.example", "root", "{alice}"] |
      | ["p", "{alice}"]                                             |
      | ["p", "{carol}"]                                             |
    When the draft reposts the event reply
    Then the draft's tags are
      | ["e", "{reply.id}", "", "{bob}"] |
      | ["p", "{bob}"]                   |
    And the draft finalized for dave has kind 6 and the JSON of the event reply

  Scenario: Reposting a NIP-22 comment does not copy root or parent thread tags
    Given the event article of kind 30023 by alice with the tags
      | ["d", "post"] |
    And the signed event comment of kind 1111 by bob with the tags
      | ["A", "30023:{alice}:post"]          |
      | ["K", "30023"]                       |
      | ["P", "{alice}"]                     |
      | ["a", "30023:{alice}:post"]          |
      | ["e", "{article.id}", "", "{alice}"] |
      | ["k", "30023"]                       |
      | ["p", "{alice}"]                     |
      | ["p", "{carol}"]                     |
    When the draft reposts the event comment
    Then the draft's tags are
      | ["e", "{comment.id}", "", "{bob}"] |
      | ["p", "{bob}"]                     |
      | ["k", "1111"]                      |
    And the draft finalized for dave has kind 16 and the JSON of the event comment

  Scenario: Reposting a NIP-70 protected event leaves content empty
    Given the signed event secret of kind 1 by alice with the tags
      | ["-"] |
    When the draft reposts the event secret
    Then the draft's tags are
      | ["e", "{secret.id}", "", "{alice}"] |
      | ["p", "{alice}"]                    |
    And the draft finalized for bob has kind 6 and content ""

  Scenario: Reposting an unsigned event leaves content empty
    Given the event unsigned of kind 30023 by alice with the tags
      | ["d", "draft"] |
    When the draft reposts the event unsigned
    Then the draft's tags are
      | ["a", "30023:{alice}:draft"]          |
      | ["e", "{unsigned.id}", "", "{alice}"] |
      | ["p", "{alice}"]                      |
      | ["k", "30023"]                        |
    And the draft finalized for bob has kind 16 and content ""

  Scenario: Reposting a repost produces kind 16 with k 6 and does not inherit inner tags
    Given the event note of kind 1 by alice
    And the signed event boost of kind 6 by bob with the tags
      | ["e", "{note.id}", "", "{alice}"] |
      | ["p", "{alice}"]                  |
    When the draft reposts the event boost
    Then the draft's tags are
      | ["e", "{boost.id}", "", "{bob}"] |
      | ["p", "{bob}"]                   |
      | ["k", "6"]                       |
    And the draft finalized for carol has kind 16 and the JSON of the event boost

  Scenario: A repost stays an ordinary draft whose content and creation time can be edited
    Given the signed event note of kind 1 by alice
    When the draft reposts the event note
    And the draft's content is set to ""
    And the draft's creation time is set to 5000
    Then the draft finalized for bob has kind 6 and content ""
    And the finalized event has the creation time 5000
    And the draft's tags are
      | ["e", "{note.id}", "", "{alice}"] |
      | ["p", "{alice}"]                  |
