Feature: Single-socket NIP-42 relay authentication
  A Relay socket handles NIP-42 AUTH challenges through its ordered policy chain,
  tracks RelayAuthState live, signs kind 22242 events without leaking them to fava-events,
  parks and retries auth-required REQs and sends, and resets cleanly on disconnect.

  Scenario: Proactive AUTH transitions state, rewrites open REQs on OK true, and never leaks to event sink
    Given a fresh stepped relay for "wss://relay1.example" with an interactive auth policy
    When Alice opens an authenticated request for kinds [1] and authors [alice] on the relay
    And the next connection attempt succeeds
    And the relay writes the pending REQ after debounce
    And the relay sends AUTH challenge "proactive-challenge"
    Then the relay authentication state becomes Requested
    When the interactive auth policy approves as Alice
    Then the relay writes an AUTH event of kind 22242 for Alice with challenge "proactive-challenge"
    And the relay authentication state is Authenticating as Alice
    When the relay accepts the AUTH event
    Then the relay authentication state becomes Authenticated as Alice
    And the relay rewrites the open REQ under the same subscription ID
    And the event sink has received 0 events

  Scenario: CLOSED auth-required parks a REQ and recovers with events and EOSE after AUTH OK true
    Given a fresh stepped relay for "wss://relay1.example" that auto-authenticates as Alice
    When Alice opens an authenticated request for kinds [1] and authors [alice] on the relay with callbacks
    And the next connection attempt succeeds
    And the relay writes the pending REQ after debounce
    And the relay replies with CLOSED "auth-required: login first" on Alice's subscription
    Then Alice's request progress is Active with eose false
    And Alice's on_closed callback has received nothing
    When the relay sends AUTH challenge "closed-challenge"
    Then the relay writes an AUTH event of kind 22242 for Alice with challenge "closed-challenge"
    When the relay accepts the AUTH event
    Then the relay rewrites the open REQ under the same subscription ID
    When the relay replies with an EVENT by alice saying "private note" on the latest REQ
    And the relay replies with EOSE on the latest REQ
    Then Alice's request progress becomes Active with eose true
    And Alice's on_eose callback has fired 1 time
    And Alice's on_closed callback has received nothing
    And the event sink has received "private note" from "wss://relay1.example"

  Scenario: Send parks on auth-required while interactive policy waits and unrelated reads continue
    Given a fresh stepped relay for "wss://relay1.example" with an interactive auth policy
    When Alice sends authenticated note "gated post" on the relay
    And the next connection attempt succeeds
    And the relay writes the queued EVENT immediately
    And the relay refuses Alice's event with "auth-required: auth to write"
    And the relay sends AUTH challenge "send-challenge"
    Then the relay authentication state becomes Requested
    And Alice's send is still pending
    When Bob opens a request for kinds [1] and authors [bob] on the relay
    And the relay writes the pending REQ after debounce
    And the relay replies with an EVENT by bob saying "unrelated read" on the latest REQ
    And the relay replies with EOSE on the latest REQ
    Then Bob's request progress becomes Active with eose true
    And the event sink has received "unrelated read" from "wss://relay1.example"
    When the interactive auth policy approves as Alice
    Then the relay writes an AUTH event of kind 22242 for Alice with challenge "send-challenge"
    When the relay accepts the AUTH event
    And the relay writes the queued EVENT and REQ immediately
    And the relay replies OK true with message "stored" for Alice's event
    Then Alice's send resolves to Accepted with message "stored"

  Scenario: Policy decline ends waiting REQ and waiting send with their auth-required messages
    Given a fresh stepped relay for "wss://relay1.example" that declines all auth
    When Alice opens an authenticated request for kinds [1] and authors [alice] on the relay with callbacks
    And Alice sends authenticated note "will fail" on the relay
    And the next connection attempt succeeds
    And the relay writes the queued EVENT and REQ after debounce
    And the relay replies with CLOSED "auth-required: no read" on Alice's subscription
    And the relay refuses Alice's event with "auth-required: no write"
    And the relay sends AUTH challenge "decline-challenge"
    Then Alice's waiting send resolves to Refused with message "auth-required: no write"
    And Alice's request progress becomes Closed with "auth-required: no read" and eose false
    And Alice's on_closed callback has received "auth-required: no read"
    And the relay authentication state is Rejected

  Scenario: Relay rejecting AUTH with OK false ends waiting work with the AUTH refusal message
    Given a fresh stepped relay for "wss://relay1.example" that auto-authenticates as Alice
    When Alice opens an authenticated request for kinds [1] and authors [alice] on the relay with callbacks
    And Alice sends authenticated note "rejected auth" on the relay
    And the next connection attempt succeeds
    And the relay writes the queued EVENT and REQ after debounce
    And the relay replies with CLOSED "auth-required: read" on Alice's subscription
    And the relay refuses Alice's event with "auth-required: write"
    And the relay sends AUTH challenge "reject-challenge"
    Then the relay writes an AUTH event of kind 22242 for Alice with challenge "reject-challenge"
    When the relay rejects the AUTH event with "restricted: banned"
    Then Alice's waiting send resolves to Refused with message "restricted: banned"
    And Alice's request progress becomes Closed with "restricted: banned" and eose false
    And Alice's on_closed callback has received "restricted: banned"
    And the relay authentication state becomes Rejected with "restricted: banned"

  Scenario: Ordered policy chain skips None policies and stops at first decision
    Given a fresh stepped relay for "wss://relay1.example" with an ordered chain ending in Alice
    When Alice opens an authenticated request for kinds [1] and authors [alice] on the relay
    And the next connection attempt succeeds
    And the relay writes the pending REQ after debounce
    And the relay sends AUTH challenge "chain-challenge"
    Then the relay writes an AUTH event of kind 22242 for Alice with challenge "chain-challenge"
    And the policy chain evaluated policies "pass,approve"

  Scenario: Already-authenticated socket ends subsequent auth-required without looping
    Given a fresh stepped relay for "wss://relay1.example" that auto-authenticates as Alice
    When Alice opens an authenticated request for kinds [1] and authors [alice] on the relay
    And the next connection attempt succeeds
    And the relay writes the pending REQ after debounce
    And the relay sends AUTH challenge "first-auth"
    Then the relay writes an AUTH event of kind 22242 for Alice with challenge "first-auth"
    When the relay accepts the AUTH event
    Then the relay rewrites the open REQ under the same subscription ID
    When the relay replies with CLOSED "auth-required: still denied" on Alice's subscription
    Then Alice's request progress becomes Closed with "auth-required: still denied" and eose false
    And the auth policy was invoked 1 time

  Scenario: Reconnect resets authentication state and clears declines
    Given a fresh stepped relay for "wss://relay1.example" that declines once then approves as Alice
    When Alice opens an authenticated request for kinds [1] and authors [alice] on the relay
    And the next connection attempt succeeds
    And the relay writes the pending REQ after debounce
    And the relay sends AUTH challenge "conn-1"
    Then the relay authentication state becomes Rejected
    When the relay drops the active connection
    Then the relay authentication state becomes Unauthenticated
    When 100 milliseconds elapse
    And the next connection attempt succeeds
    And the relay writes 1 queued REQs immediately
    And the relay sends AUTH challenge "conn-2"
    Then the relay writes an AUTH event of kind 22242 for Alice with challenge "conn-2"
    When the relay accepts the AUTH event
    Then the relay authentication state becomes Authenticated as Alice
