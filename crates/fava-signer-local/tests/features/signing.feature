Feature: LocalSigner event signing
  fava-signer-local signs EventBuilder drafts directly into verifying BIP-340 Nostr events,
  derives and signs fresh events from existing events, and signs finalized event ids while refusing
  author mismatches.

  # FR-003: 48791/transcript^428, ^1525 (2026-10-28)
  @FR-003
  Scenario: Signing an event builder produces a verifying BIP-340 signed event
    Given a generated local signer named alice
    When alice signs a draft of kind 1 with content "hello nostr"
    Then signing succeeds
    And the signed event has author alice
    And the signed event has kind 1 and content "hello nostr"
    And the signed event verifies as a valid BIP-340 Nostr event

  # FR-003: 48791/transcript^676 (2026-10-28)
  @FR-003
  Scenario: Signing an existing event by another author derives a fresh signed event
    Given a generated local signer named alice
    And a generated local signer named bob
    And bob has signed a draft of kind 7 with content "+" at creation time 1000
    When alice signs that existing event directly
    Then signing succeeds
    And the signed event has author alice
    And the signed event has kind 7 and content "+"
    And the signed event has a different id and creation time from the original event
    And the signed event verifies as a valid BIP-340 Nostr event

  # FR-004: docs/EXPLICIT_REQUIREMENTS.md L563-569, L584 (2026-10-14, 2026-10-27)
  @FR-004
  Scenario: Requesting a signature over a finalized event signs its id and refuses author mismatches
    Given a generated local signer named alice
    And a generated local signer named bob
    And a finalized unsigned event of kind 1 by alice with content "fixed" at creation time 1000
    When alice produces a signature for that finalized event
    Then producing the signature succeeds
    And attaching that signature to the finalized event verifies as a valid BIP-340 Nostr event
    When bob produces a signature for that finalized event
    Then producing the signature fails with a pubkey mismatch error
