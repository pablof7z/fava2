Feature: Live resolution of NIP-5D manifests over fava
  fava-napplets resolves typed manifest references and reactive author sets over fava, supporting
  additive relay hints, replaceable and addressable updates, NIP-09 deletion retraction, drop
  teardown, and cache-only reads without opening relay requests.

  # FR-003: 49306/transcript^0, ^22 (2026-11-30)
  @FR-003
  Scenario: Resolving a kind 5129 snapshot manifest using additive relay hints and closing on drop
    Given a fava client with no default router
    And relay "wss://hint.example" stores a kind 5129 snapshot manifest by alice titled "v1" with hash v1 at time 10
    When the host resolves that snapshot reference using additive relay hint "wss://hint.example"
    Then the live query emits the snapshot manifest with hash v1
    When the host drops the live handle and subscription
    Then the relay request to "wss://hint.example" is closed

  # FR-003: 49306/transcript^0, ^22 (2026-11-30)
  @FR-003
  Scenario: Resolving a kind 15129 root manifest tracks newer versions and ignores older arrivals
    Given a fava client routed to relay "wss://relay.example"
    When the host resolves the kind 15129 root reference for alice
    And relay "wss://relay.example" pushes a kind 15129 root manifest by alice titled "v2" with hash v2 at time 20
    Then the live query emits 1 manifest with hash v2
    When relay "wss://relay.example" pushes an older kind 15129 root manifest by alice titled "v1" with hash v1 at time 10
    Then the live query still emits 1 manifest with hash v2
    When relay "wss://relay.example" pushes a newer kind 15129 root manifest by alice titled "v3" with hash v3 at time 30
    Then the live query emits 1 manifest with hash v3

  # FR-003: 49306/transcript^0, ^22 (2026-11-30)
  @FR-003
  Scenario: Resolving a kind 35129 named manifest isolates identifiers, updates, and retracts on deletion or invalid replacement
    Given a fava client routed to relay "wss://relay.example"
    When the host resolves the kind 35129 named references "calendar" and "feed" for alice
    And relay "wss://relay.example" pushes kind 35129 manifest "calendar" by alice titled "Calendar v1" with hash v1 at time 10
    And relay "wss://relay.example" pushes kind 35129 manifest "feed" by alice titled "Feed v1" with hash v2 at time 10
    Then the "calendar" live query emits title "Calendar v1" and hash v1
    And the "feed" live query emits title "Feed v1" and hash v2
    When relay "wss://relay.example" pushes kind 35129 manifest "calendar" by alice titled "Calendar v2" with hash v3 at time 20
    Then the "calendar" live query emits title "Calendar v2" and hash v3
    And the "feed" live query still emits hash v2
    When relay "wss://relay.example" pushes a malformed kind 35129 manifest "calendar" by alice without an artifact hash at time 30
    Then the "calendar" live query retracts to empty
    When relay "wss://relay.example" pushes a NIP-09 deletion by alice for "feed" at time 40
    Then the "feed" live query retracts to empty

  # FR-003: 49306/transcript^0, ^22 (2026-11-30)
  @FR-003
  Scenario: Resolving a cached manifest offline and querying the cache opens zero relay requests
    Given a fava client with no default router
    And alice publishes kind 35129 manifest "calendar" titled "Calendar" with hash v1 locally
    When the host resolves kind 35129 named reference "calendar" for alice with relays disabled
    Then the live query emits 1 manifest with hash v1
    And a one-shot cache query for that reference returns title "Calendar" and hash v1
    And zero relay requests were opened

  # FR-003: 49306/transcript^0, ^22, ^85 (2026-11-30)
  @FR-003
  Scenario: Discovering manifests by reactive authors opens no relay request when empty and streams valid manifests once set
    Given a fava client routed to relay "wss://relay.example"
    And relay "wss://relay.example" stores a mixed catalog for alice and bob
    When the host subscribes to living manifests for an empty reactive author set
    Then zero relay requests were opened and the discovery set is empty
    When the reactive author set is updated to alice
    Then the living discovery set emits alice's valid 35129 and 15129 manifests newest first
    And querying all manifest kinds for alice returns all 3 valid manifest kinds while skipping invalid and unrelated events
