Feature: Asynchronous event signing
  fava-signer exposes one asynchronous Signer trait whose sign() method finalizes drafts or
  derives fresh events from existing ones and attaches the signer's signature directly without
  verifying it.

  # FR-001, FR-002, FR-003: 48262/transcript^6251 (2026-10-23), 48791/transcript^428 (2026-10-28), 2716/transcript^1221 (2026-10-10)
  @FR-001 @FR-002 @FR-003
  Scenario: Signing an event builder keeps explicit fields and attaches the signature without verifying it
    Given a signer for alice returning a fixed signature
    When alice signs a draft of kind 1 with content "hello" and creation time 1000
    Then signing succeeds
    And the signed event has author alice
    And the signed event has kind 1
    And the signed event has content "hello"
    And the signed event has creation time 1000
    And the signed event has alice's fixed signature attached without verification
    And the signer's signature operation was called 1 time

  # FR-002: 48791/transcript^676 (2026-10-28)
  @FR-002
  Scenario: Signing an existing event derives a fresh event with cleared author, time, id, and signature
    Given an existing event of kind 7 by bob at creation time 1000 with content "+" and tag "t" = "nostr"
    And a signer for alice returning a fixed signature
    When alice signs that existing event
    Then signing succeeds
    And the signed event has author alice
    And the signed event has kind 7
    And the signed event has content "+"
    And the signed event has tag "t" = "nostr"
    And the signed event has a different id and creation time from the existing event
    And the signed event has alice's fixed signature attached without verification

  # FR-001, FR-003: 2716/transcript^3129 (2026-10-14), 48802/transcript^9 (2026-10-28)
  @FR-001 @FR-003
  Scenario: Requesting a signature directly on a fixed event through Arc<dyn Signer> returns only the signature
    Given an existing event of kind 1 by alice at creation time 1000 with content "fixed"
    And a signer for alice returning a fixed signature
    When alice requests a direct signature on that existing event through Arc<dyn Signer>
    Then the direct signature succeeds with alice's fixed signature
    And the signer's signature operation was called 1 time

  # FR-002: 48791/transcript^428 (2026-10-28)
  @FR-002
  Scenario: Signing a draft without a kind fails with a build error without calling the signer
    Given a signer for alice returning a fixed signature
    When alice signs an empty draft with no kind
    Then signing fails with a missing-kind build error
    And the signer's signature operation was called 0 times

  # FR-001, FR-002: 48802/transcript^9 (2026-10-28)
  @FR-001 @FR-002
  Scenario: A signer refusal surfaces as a signer error
    Given a refusing signer for alice with message "declined"
    When alice signs a draft of kind 1 with content "hello"
    Then signing fails with signer error "declined"
