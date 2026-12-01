Feature: Relay-restricted queries with confirmed and in-memory intended relays
  Relay-restricted queries admit events confirmed on or currently intended for any admitted relay.
  Intended relays stay in memory, replace non-additively, never alter confirmed EventWithRelays
  provenance, and do not persist across store reopen.

  # FR-007: 48267/transcript^1500 (2026-10-23), 48858/transcript^512 (2026-10-28), 50744/transcript^287,458 (2026-11-09)
  @FR-007
  Scenario: Relay-restricted queries admit events confirmed on or currently intended for those relays
    Given a gated cache
    When the cache accepts note N by alice at time 1 with no confirmed relays
    Then querying the cache without relay restriction returns N with empty confirmed relays
    And querying the cache restricted to relays "wss://a.example" returns empty
    And querying the cache restricted to no relays returns empty
    When intended relays for N are set to "wss://a.example"
    Then querying the cache restricted to relays "wss://a.example" returns N with empty confirmed relays
    And querying the cache restricted to relays "wss://b.example" returns empty
    When intended relays for N are set to "wss://b.example"
    Then querying the cache restricted to relays "wss://b.example" returns N with empty confirmed relays
    And querying the cache restricted to relays "wss://a.example" returns empty
    When the cache confirms note N on relay "wss://a.example"
    And intended relays for N are cleared
    Then querying the cache restricted to relays "wss://a.example" returns N with confirmed relays "wss://a.example"
    And querying the cache restricted to relays "wss://b.example" returns empty
    When intended relays for N are set to "wss://b.example"
    And all queued physical writes finish
    And the cache is reopened on the same physical backend
    Then querying the cache restricted to relays "wss://a.example" returns N with confirmed relays "wss://a.example"
    And querying the cache restricted to relays "wss://b.example" returns empty
    And intended relays for N are empty
