Feature: Constructing and publishing to simple groups
  SimpleGroup holds a nonempty group id and a fixed nonempty array of relay URLs. Publishing is
  kind-blind, appends any missing h tag once, and delegates delivery solely to the selected
  groups' relays via fava's ordinary PublishBuilder.

  # FR-001: 1117/transcript^489, ^650 (2026-09-30), 1911/transcript^4916, ^5060 (2026-08-25)
  @FR-001
  Scenario: Constructing a simple group requires a nonempty id and valid relays while preserving order
    When I construct a simple group with empty id on "wss://pizza.example"
    Then simple group construction fails
    When I construct a simple group "pizza" with no relays
    Then simple group construction fails
    When I construct a simple group "pizza" on relays "https://not-ws.example"
    Then simple group construction fails
    When I construct a simple group "pizza" on relays "wss://two.example,wss://one.example,wss://two.example"
    Then simple group construction succeeds with id "pizza" and relays "wss://two.example,wss://one.example,wss://two.example"

  # FR-002: 10991/transcript^4 (2026-06-28), 11308/transcript^21 (2026-07-28), 49113/transcript^517 (2026-11-09)
  @FR-002
  Scenario: Publishing an arbitrary event kind adds the group h tag and targets only the group relay
    Given a fava runtime logged in as alice
    And a simple group pizza on "wss://pizza.example"
    When I publish a kind 9999 draft with content "hello group" to simple group pizza
    Then the published event has kind 9999 and content "hello group"
    And the published event is authored by alice
    And the published event's tags are
      | ["h", "pizza"] |
    And the publication targets only relays "wss://pizza.example"

  # FR-002, FR-003: 1860/transcript^74, ^89 (2026-08-26), 49113/transcript^517 (2026-11-09)
  @FR-002 @FR-003
  Scenario: Publishing one event into multiple simple groups adds each missing h tag and targets their relay union
    Given a fava runtime logged in as alice
    And a simple group pizza on "wss://pizza.example"
    And a simple group pasta on "wss://pasta.example"
    When I publish a kind 1 draft with content "cross-posted" already tagged for pizza into pizza and pasta with outside relay "wss://outside.example"
    Then the published event has kind 1 and content "cross-posted"
    And the published event's tags are
      | ["h", "pizza"] |
      | ["h", "pasta"] |
    And the publication targets only relays "wss://pizza.example,wss://pasta.example"
    And relay "wss://outside.example" receives no connections

  # FR-002, FR-004: 49113/transcript^517 (2026-11-09), 11308/transcript^48 (2026-07-28)
  @FR-002 @FR-004
  Scenario: Publishing with an explicit session signs and delivers as that account
    Given a stepped fava runtime logged in as alice with group pizza on "wss://pizza.example"
    When I publish a join request with code "welcome" to simple group pizza using bob's session
    Then relay "wss://pizza.example" receives and accepts a kind 9021 event signed by bob with rows
      | ["h", "pizza"]      |
      | ["code", "welcome"] |
