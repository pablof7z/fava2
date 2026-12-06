Feature: Decoding and reading simple-group state and content
  fava-simple-groups decodes kind-39000 metadata, kind-39001 administrators, and kind-39002
  members per selected relay without NIP-11 waits, retains event_id and relay_pubkey on every
  snapshot, tracks the single newest state event per relay, separates relay availability from
  last-known snapshots, and subscribes to caller-chosen content kinds restricted to the group's
  relays.

  # FR-005: 1153/transcript^806 (2026-09-03), 1911/transcript^1529 (2026-08-24)
  @FR-005
  Scenario: Decoding kind-39000 metadata retains event identity, skips malformed optional values, and keeps all original rows
    Given a kind 39000 metadata event for pizza with rows
      | ["d", "pizza"]                         |
      | ["name", "Pizza Lovers"]               |
      | ["about", "All about pizza"]           |
      | ["private"]                            |
      | ["closed"]                             |
      | ["supported_kinds", "1", "bad", "30023"] |
      | ["child", "second"]                    |
      | ["strange", "keep-me"]                 |
      | ["child", "first"]                     |
    When I decode that metadata event
    Then the decoded metadata keeps the event identity and signer relay_one
    And the decoded metadata has id "pizza", name "Pizza Lovers", and about "All about pizza"
    And the decoded metadata has private true, closed true, and restricted false
    And the decoded metadata has supported kinds "1,30023" and children "second,first"
    And the decoded metadata retains 9 original rows

  # FR-006: per-relay metadata snapshots with single-newest cross-signer replacement
  @FR-006
  Scenario: Per-relay group metadata tracks the single newest event per relay without NIP-11
    Given a fava runtime with multi-relay group pizza on "wss://one.example,wss://two.example"
    And relay "wss://one.example" serves metadata "A100" for pizza signed by relay_one at time 100
    And relay "wss://two.example" serves metadata "B200" for pizza signed by relay_two at time 200
    When I observe per-relay live metadata for simple group pizza
    Then relay "wss://one.example" live metadata becomes "A100" signed by relay_one
    And relay "wss://two.example" live metadata becomes "B200" signed by relay_two
    When relay "wss://one.example" pushes metadata "A300" for pizza signed by relay_one_rotated at time 300
    Then relay "wss://one.example" live metadata becomes "A300" signed by relay_one_rotated
    And relay "wss://two.example" live metadata stays "B200"
    When relay "wss://one.example" pushes metadata "A150" for pizza signed by relay_one at time 150
    Then relay "wss://one.example" live metadata stays "A300"

  # FR-007: per-relay admins and members snapshots with event identity and single-newest cross-signer replacement
  @FR-007
  Scenario: Per-relay kind-39001 admins and kind-39002 members keep event identity, skip malformed p rows, and replace across signers
    Given a fava runtime with multi-relay group pizza on "wss://one.example,wss://two.example"
    And relay "wss://one.example" serves admin bob with role "moderator" and member bob for pizza signed by relay_one with a malformed p row
    And relay "wss://two.example" serves admin carol with role "gardener" and member carol for pizza signed by relay_two with a malformed p row
    When I read per-relay admins and members for simple group pizza
    Then relay "wss://one.example" reports admin bob with role "moderator" and member bob signed by relay_one
    And relay "wss://two.example" reports admin carol with role "gardener" and member carol signed by relay_two
    When relay "wss://one.example" pushes admin carol with role "owner" and member carol for pizza signed by relay_one_rotated at time 50
    Then relay "wss://one.example" reports only admin carol with role "owner" and only member carol signed by relay_one_rotated
    And relay "wss://two.example" still reports admin carol with role "gardener" and member carol signed by relay_two

  # Ongoing live monitoring with honest availability and last-known separation (US3)
  @US3
  Scenario: Ongoing live members read separates catch-up, present empty state, refusal, and reconnect from last-known snapshot
    Given a stepped fava runtime logged in as alice with group pizza on "wss://one.example"
    When I start an ongoing live members read for simple group pizza on "wss://one.example"
    Then the live members read is catching up before EOSE with no snapshot
    When stepped relay "wss://one.example" delivers member bob signed by relay_one at time 100 and EOSE
    Then the live members snapshot contains bob signed by relay_one and EOSE is complete
    When stepped relay "wss://one.example" delivers an empty members event signed by relay_one at time 200
    Then the live members snapshot is present and empty signed by relay_one
    When stepped relay "wss://one.example" sends CLOSED with reason "restricted: members only"
    Then the live members progress is closed with reason "restricted: members only" while keeping the last-known snapshot
    When stepped relay "wss://one.example" disconnects and reconnects without EOSE yet
    Then the live members progress has EOSE incomplete while keeping the last-known snapshot
    When stepped relay "wss://one.example" sends EOSE on the reconnected session
    Then the live members progress has EOSE complete while keeping the last-known snapshot

  # FR-008: 50739/transcript^1331, ^1358 (2026-11-09), protocols.md L640-645 (2026-08-26)
  @FR-008
  Scenario: Subscribing to group content injects the h filter with caller-chosen kinds and limit on group relays only
    Given a fava runtime logged in as alice
    And a simple group pizza on "wss://one.example"
    When I subscribe to content of simple group pizza for kinds "1,42" with limit 25 and outside relay "wss://outside.example"
    Then relay "wss://one.example" receives a REQ with h "pizza", kinds "1,42", and limit 25
    And relay "wss://outside.example" receives no connections
