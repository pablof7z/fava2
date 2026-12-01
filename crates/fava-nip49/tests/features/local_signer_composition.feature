Feature: Composing fava-nip49 with LocalSigner
  An application exports a LocalSigner's private key to ncryptsec and imports a LocalSigner
  directly from fava_nip49::decrypt without coupling fava-nip49 to fava-signer-local.

  # FR-003: 48731/transcript^6, ^19 (2026-10-27), 48791/transcript^342 (2026-10-28)
  @FR-003
  Scenario: Exporting a LocalSigner private key to ncryptsec and importing it back
    Given a generated LocalSigner
    When the signer's private key is encrypted with password "mypassword"
    Then encryption succeeds
    And the encrypted text starts with "ncryptsec1"
    When a LocalSigner is imported from the encrypted text with password "mypassword"
    Then signer import succeeds
    And the imported signer has the same private key as the original signer

  # FR-001, FR-003: 48731/transcript^6, ^19 (2026-10-27), 48791/transcript^342 (2026-10-28)
  @FR-001 @FR-003
  Scenario: Importing a LocalSigner directly from an existing ncryptsec
    Given an existing ncryptsec for private key hex "3501454135014541350145413501453fefb02227e449e57cf4d3a3ce05378683" encrypted with password "mypassword"
    When a LocalSigner is imported from the ncryptsec with password "mypassword"
    Then signer import succeeds
    And the imported signer's private key matches hex "3501454135014541350145413501453fefb02227e449e57cf4d3a3ce05378683"
