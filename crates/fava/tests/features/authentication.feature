Feature: End-to-end NIP-42 relay authentication through Fava
  Fava::builder installs ordered PreparedAuthPolicy recipes before routers and restored
  publication delivery start, ships AcceptUserRelays (NIP-65 kind 10002) and Decline,
  splits pooled sockets in place upon authentication, authenticates publications as the
  acting session, and invokes app policies asynchronously even when logged out.

  Scenario: AcceptUserRelays authenticates read, write, and unmarked NIP-65 relays and falls through for unlisted relays
    Given Fava is assembled with AcceptUserRelays and a declining spy fallback policy
    And alice logs in with a signer
    And cached kind 10002 relay list for alice lists "read-r:read, write-r:write, both-r"
    When alice subscribes to private notes on challenging relays "read-r, write-r, both-r"
    Then each of relays "read-r, write-r, both-r" authenticated as alice and delivered its private note
    And the fallback spy policy was invoked for relays ""
    When alice subscribes to private notes on challenging relay "unlisted-r"
    Then relay "unlisted-r" received zero AUTH frames and closed the subscription
    And the fallback spy policy was invoked for relays "unlisted-r"

  Scenario: Restored unpublished event authenticates cleanly on FavaBuilder::build startup
    Given a publication store with a pre-signed note "restored-secret" by alice targeting challenging relay "startup-r"
    When Fava is assembled with a startup policy granting alice's signer
    Then relay "startup-r" challenges and accepts the restored note "restored-secret" after AUTH as alice

  Scenario: Multi-account pool splits in place on authentication while keeping existing subscriptions alive
    Given Fava is assembled with a multi-account app auth policy for "alice, bob" and stepped relay "shared-r"
    And alice logs in with a signer
    When alice and bob share an unauthenticated socket on relay "shared-r"
    Then relay "shared-r" has 1 connection and 1 pooled relay
    When bob publishes a note on relay "shared-r" and authenticates in place
    Then bob's publication on relay "shared-r" is accepted and alice's existing subscription still receives live events
    When alice opens a new subscription on relay "shared-r"
    Then relay "shared-r" has 2 concurrent connections and the second pooled relay is unauthenticated

  Scenario: Publishing another author's pre-signed event authenticates as the logged-in session
    Given Fava is assembled with a session-backed auth policy and stepped relay "repub-r"
    And alice logs in with a signer
    When alice publishes bob's pre-signed note "bob-note" to challenging relay "repub-r"
    Then relay "repub-r" receives AUTH signed by alice and accepts the publication under alice's session

  Scenario: Logged-out AUTH challenge invokes app policy which can sign in and authenticate
    Given Fava is assembled with a logged-out sign-in policy for alice and stepped relay "anon-r"
    When an anonymous subscription starts on challenging relay "anon-r"
    Then the policy observed no account, logged alice in, authenticated as alice, and delivered the note

  Scenario: Async interactive policy parks publication until approved
    Given Fava is assembled with an interactive oneshot auth policy and stepped relay "prompt-approve-r"
    And alice logs in with a signer
    When alice publishes a note to challenging relay "prompt-approve-r" and waits for the auth prompt
    Then the publication on relay "prompt-approve-r" is still parked with zero AUTH frames
    When the interactive prompt approves authentication as alice
    Then relay "prompt-approve-r" receives AUTH as alice and accepts the publication

  Scenario: Async interactive policy records Refused when declined
    Given Fava is assembled with an interactive oneshot auth policy and stepped relay "prompt-decline-r"
    And alice logs in with a signer
    When alice publishes a note to challenging relay "prompt-decline-r" and waits for the auth prompt
    Then the publication on relay "prompt-decline-r" is still parked with zero AUTH frames
    When the interactive prompt declines authentication
    Then relay "prompt-decline-r" received zero AUTH frames and the publication is refused

  Scenario: Empty auth_policies declines challenges by default
    Given Fava is assembled with default empty auth policies and stepped relays "default-pub-r, default-sub-r"
    And alice logs in with a signer
    When alice publishes a note to challenging relay "default-pub-r" with no auth policy
    Then relay "default-pub-r" received zero AUTH frames and the publication is refused
    When alice subscribes to challenging relay "default-sub-r" with no auth policy
    Then relay "default-sub-r" received zero AUTH frames and closed the subscription
