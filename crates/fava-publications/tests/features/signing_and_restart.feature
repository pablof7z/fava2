Feature: Async signing and restart recovery with bind_signer
  Unsigned publications remain immediately visible with their fixed authoring id and created_at
  while awaiting an async signer, surface signer refusals as live runtime state without mutating
  the saved record, and resume cleanly across restarts once bind_signer supplies the author's
  signer.

  # FR-005, FR-006: 9060/transcript^91, 1190/transcript^157, docs/specs/publications.md L324
  @FR-005 @FR-006
  Scenario: Slow async signer completes signing with fixed metadata and delivers to target relays
    Given an open publications instance with delivery started
    And a deferred async signer for alice
    When alice publishes a kind 1 builder at creation time 1000 with content "offline note" using the deferred signer to exclusive relays
      | wss://r1.example |
    Then publishing succeeds
    And the publication's live signature state is "waiting for the signer"
    And on_event emitted the publication event unsigned at creation time 1000 with empty confirmed relays
    When alice's deferred signer resolves with a valid signature
    Then the publication eventually becomes signed keeping its original id and creation time 1000
    And the publication eventually reaches relay "wss://r1.example" as accepted
    And on_event emitted the signed publication event with confirmed relays
      | wss://r1.example |

  # FR-005, FR-006: docs/specs/publications.md L203, 48262/transcript^7289
  @FR-005 @FR-006
  Scenario: Signer refusal surfaces live signing_error without mutating the durable record
    Given an open publications instance with delivery started
    And a refusing signer for alice with error "user declined"
    When alice publishes a kind 1 builder with content "declined" using the refusing signer to exclusive relays
      | wss://r1.example |
    Then publishing succeeds
    And the publication eventually reports a signing error containing "user declined"
    And relay "wss://r1.example" received 0 connection attempts
    And the stored record for the publication is unsigned
    And the publication is not terminal
    When publications is reopened from the same store
    Then the reopened publication has no signing error

  # FR-006, FR-011: 48802/transcript^148, 48802/transcript^234, 48271/transcript^3460
  @FR-006 @FR-011
  Scenario: Reopening restores unfinished unsigned work silently and resumes after bind_signer
    Given an open publications instance
    When alice publishes a kind 1 builder with content "survives restart" to exclusive relays
      | wss://r1.example |
    Then publishing succeeds
    When publications is reopened from the same store with fresh callbacks
    Then on_event emitted 0 events
    When restore_events runs
    Then on_event emitted the publication event with confirmed relays
    And on_intended_relays projected the publication event with relays
      | wss://r1.example |
    When delivery starts on the reopened instance
    Then the publication eventually reports signer unavailable for alice
    When alice's signer is bound via bind_signer
    Then the publication eventually becomes signed
    And the publication eventually reaches relay "wss://r1.example" as accepted

  # FR-011: docs/specs/publications.md L1227, 48271/transcript^3460
  @FR-011
  Scenario: Already-terminal publications are not emitted or redelivered after reopen
    Given an open publications instance
    And an already-signed event by alice with content "already done"
    When alice republishes that signed event to exclusive relays
      | wss://r1.example |
    And relay "wss://r1.example" answers accepted with "done"
    Then the publication is terminal
    When publications is reopened from the same store with fresh callbacks
    And restore_events runs
    And delivery starts on the reopened instance
    Then on_event emitted 0 events
    And relay "wss://r1.example" received 0 connection attempts
