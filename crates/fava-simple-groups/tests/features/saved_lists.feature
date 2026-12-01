Feature: Reading and editing kind-10009 saved simple-group lists
  fava-simple-groups owns kind-10009 saved simple-group lists on top of fava-nip51. Public edits
  leave existing ciphertext untouched; private edits require encryption before finalizing and
  preserve unknown encrypted rows; saved_simple_groups retains who saved each group.

  # FR-009: 17599/transcript^8 (2026-08-12), 48997/transcript^572 (2026-11-02), 17541/transcript^11001 (2026-08-12)
  @FR-009
  Scenario: Building a kind-10009 saved list from scratch records groups per relay, relays, and saver attribution
    Given an empty saved simple-groups list
    When the saved list adds group pizza on "wss://pizza.example,wss://mirror.example"
    And the saved list adds browser relay "wss://browser.example"
    And the saved list also carries a malformed group row
    And the saved list is finalized for alice
    Then saved list finalization succeeds with kind 10009
    And the finalized saved list tags are
      | ["group", "pizza", "wss://pizza.example"]  |
      | ["group", "pizza", "wss://mirror.example"] |
      | ["r", "wss://browser.example"]             |
      | ["group", "", "wss://pizza.example"]       |
    And saved_simple_groups reports 2 groups saved by alice on "wss://pizza.example,wss://mirror.example"

  # FR-009, FR-010: 17539/transcript^22858 (2026-08-13), 48997/transcript^572 (2026-11-02)
  @FR-009 @FR-010
  Scenario: Public-only edits on an undecrypted kind-10009 list preserve existing ciphertext untouched
    Given an existing undecrypted kind 10009 event by alice with content "ciphertext-nip04?iv=abc" and rows
      | ["group", "pizza", "wss://pizza.example", "Pizza Lovers"] |
      | ["x", "keep"]                                             |
    When a saved list starts from that undecrypted event
    And the saved list removes group pizza on "wss://pizza.example"
    And the saved list adds browser relay "wss://browser.example"
    And the saved list is finalized for alice
    Then saved list finalization succeeds with kind 10009
    And the finalized saved list keeps content "ciphertext-nip04?iv=abc"
    And the finalized saved list tags are
      | ["x", "keep"]                  |
      | ["r", "wss://browser.example"] |

  # FR-010: 48997/transcript^572 (2026-11-02), EXPLICIT_REQUIREMENTS.md L471-481 (2026-11-06)
  @FR-010
  Scenario: Mixing public and private entries in a kind-10009 list requires encryption and preserves unknown encrypted rows
    Given a fava runtime logged in as alice
    And an existing decrypted kind 10009 event by alice with public row '["x", "public"]' and encrypted rows
      | ["x", "secret-extra"]                     |
      | ["group", "old", "wss://old.example", "Old"] |
    When a saved list starts from that decrypted event
    And the saved list adds private group pizza on "wss://pizza.example"
    And the saved list adds private browser relay "wss://private.example"
    And the saved list is finalized for alice
    Then saved list finalization fails as unencrypted
    When the saved list is encrypted via fava and finalized for alice
    Then saved list finalization succeeds with kind 10009
    And decrypting the finalized saved list via fava preserves unknown encrypted row '["x", "secret-extra"]'
    And the decrypted saved list exposes groups "old,pizza" and relay "wss://private.example"
