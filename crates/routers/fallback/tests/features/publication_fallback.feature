Feature: Last-router publication fallback
  fava-router-fallback applies the same coverage model to publications as to reads: it emits its
  relays whenever the event's author or any p-tagged recipient is uncovered by earlier destinations'
  covers, stays silent once all are covered, and keeps already-opened fallback destinations when
  late coverage arrives.

  # FR-004: 794/transcript^617 (2026-09-10), 1184/transcript (2026-09-10)
  @FR-004
  Scenario: Covering a publication while its author or a recipient is uncovered
    Given a routed setup with an earlier router and FallbackRouter installed last
    And the fallback router has relay "wss://fallback.example"
    And the earlier router covers publication pubkeys "bob" on "wss://bob.example"
    When a routed publication opens for a kind 1 event by alice tagging "bob"
    Then the open route selects relays "wss://bob.example, wss://fallback.example"

  # FR-004: 794/transcript^617 (2026-09-10)
  @FR-004
  Scenario: Staying silent on a publication once author and all recipients are covered
    Given a routed setup with an earlier router and FallbackRouter installed last
    And the fallback router has relay "wss://fallback.example"
    And the earlier router covers publication pubkeys "alice, bob" on "wss://known.example"
    When a routed publication opens for a kind 1 event by alice tagging "bob"
    Then the open route does not select "wss://fallback.example"
    And the open route selects relays "wss://known.example"

  # FR-004: 794/transcript^1431 (2026-09-10)
  @FR-004
  Scenario: Earlier publication destinations with empty covers do not suppress fallback
    Given a routed setup with an earlier router and FallbackRouter installed last
    And the fallback router has relay "wss://fallback.example"
    And the earlier router emits "wss://app.example" with empty covers for publication
    When a routed publication opens for a kind 1 event by alice tagging "bob"
    Then the open route selects relays "wss://app.example, wss://fallback.example"

  # FR-005: 986/transcript^1151 (2026-09-09), 794/transcript^995 (2026-09-10)
  @FR-005
  Scenario: Keeping an already-opened publication fallback destination when late coverage arrives
    Given a routed setup with an earlier router and FallbackRouter installed last
    And the fallback router has relay "wss://fallback.example"
    And the earlier router covers publication pubkeys "bob" on "wss://bob.example"
    When a routed publication opens for a kind 1 event by alice tagging "bob"
    Then the open route selects relays "wss://bob.example, wss://fallback.example"
    When the earlier router later discovers publication coverage for "alice" on "wss://alice.example"
    Then the open route selects relays "wss://alice.example, wss://bob.example, wss://fallback.example"
    When a second routed publication opens for the same event
    Then the second route selects relays "wss://alice.example, wss://bob.example"
