Feature: Assembly via Fava::builder and live session management
  Fava assembles the domain owners in one Fava::builder(...).build() call with ordered PreparedRouter
  recipes, starts restored publication delivery after routers are installed, and owns
  the live logged-in session (log_in, log_out, current_pubkey, can_sign).

  Scenario: Fava::builder builds routers in order and starts restored publication delivery last
    Given a publication store with a pre-signed note "restored" by alice
    And ordered prepared routers "first" and "second" routing to relay "r1"
    When Fava is assembled with those routers
    Then the routers were built in order "first,second"
    And the first router build closure received RouterContext with the restored note
    And looking up the first router on the assembled Fava succeeds
    And relay "r1" receives and accepts the note "restored"

  Scenario: log_in, read-only log_in, and log_out drive live current_pubkey and can_sign
    Given a fresh Fava instance
    Then current_pubkey is none and can_sign is false
    When alice logs in with a signer
    Then current_pubkey is alice and can_sign is true
    When alice logs in again with the same signer
    Then current_pubkey did not emit an extra change
    When bob logs in read-only
    Then current_pubkey is bob and can_sign is false
    When the session logs out
    Then current_pubkey is none and can_sign is false

  Scenario: Logging in with a signer binds and resumes a restored unsigned publication
    Given a publication store with an unsigned note "waiting" by alice targeting relay "r1"
    When Fava is assembled with no routers
    Then relay "r1" has not received the note "waiting"
    When alice logs in with a signer
    Then relay "r1" receives and accepts the note "waiting"
