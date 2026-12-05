Feature: Slow-peer isolation and bounded subscription memory
  As a relay operator
  I want stalled peers isolated without blocking healthy peers and long-lived subscriptions bounded in memory

  Scenario: Slow stalled peer is disconnected without stalling ingestion or healthy peers
    Given a running relay with peer queue capacity 32
    And a stalled peer opens subscription "stalled-sub" to kind 1 and stops reading
    And peer "healthy" connects and subscribes "healthy-sub" to kind 1
    When peer "publisher" connects and publishes 400 signed kind 1 events rapidly
    Then peer "healthy" receives all 400 published events
    And the stalled peer is disconnected by the relay

  Scenario: Long-lived subscription processes 10000 regular and ephemeral events with bounded retention
    Given a running default relay
    And peer "watcher" connects and subscribes "stream" to all kinds
    When peer "publisher" connects and streams 5000 regular and 5000 ephemeral events
    Then peer "watcher" receives all 10000 streamed events
    And the relay store contains 5000 events
