Feature: Decoding and reading simple-group state and content
  fava-simple-groups decodes kind-39000 metadata, kind-39001 administrators, and kind-39002
  members from selected relays without NIP-11 waits, selects live metadata by newest created_at,
  and subscribes to caller-chosen content kinds restricted to the group's relays.

  # FR-005: 1153/transcript^806 (2026-09-03), 1911/transcript^1529 (2026-08-24)
  @FR-005
  Scenario: Decoding kind-39000 metadata skips malformed optional values and retains all original rows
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
    Then the decoded metadata has id "pizza", name "Pizza Lovers", and about "All about pizza"
    And the decoded metadata has private true, closed true, and restricted false
    And the decoded metadata has supported kinds "1,30023" and children "second,first"
    And the decoded metadata retains 9 original rows

  # FR-006: 49113/transcript^517 (2026-11-09), 50739/transcript^428, ^805, ^825 (2026-11-09)
  @FR-006
  Scenario: Live group metadata selects the newest created_at across relays without NIP-11
    Given a fava runtime with multi-relay group pizza on "wss://one.example,wss://two.example"
    And relay "wss://one.example" serves metadata "A100" for pizza signed by relay_one at time 100
    And relay "wss://two.example" serves metadata "B200" for pizza signed by relay_two at time 200
    When I observe live metadata for simple group pizza
    Then live metadata becomes "B200"
    When relay "wss://one.example" pushes metadata "A150" for pizza signed by relay_one at time 150
    Then live metadata stays "B200"
    When relay "wss://one.example" pushes metadata "A300" for pizza signed by relay_one at time 300
    Then live metadata becomes "A300"

  # FR-007: 11308/transcript^93 (2026-07-29), 49113/transcript^517 (2026-11-09)
  @FR-007
  Scenario: Per-relay kind-39001 admins and kind-39002 members keep signer attribution and skip malformed p rows
    Given a fava runtime with multi-relay group pizza on "wss://one.example,wss://two.example"
    And relay "wss://one.example" serves admin bob with role "moderator" and member bob for pizza signed by relay_one with a malformed p row
    And relay "wss://two.example" serves admin carol with role "gardener" and member carol for pizza signed by relay_two with a malformed p row
    When I read per-relay admins and members for simple group pizza
    Then relay "wss://one.example" reports admin bob with role "moderator" and member bob signed by relay_one
    And relay "wss://two.example" reports admin carol with role "gardener" and member carol signed by relay_two

  # FR-008: 50739/transcript^1331, ^1358 (2026-11-09), protocols.md L640-645 (2026-08-26)
  @FR-008
  Scenario: Subscribing to group content injects the h filter with caller-chosen kinds and limit on group relays only
    Given a fava runtime logged in as alice
    And a simple group pizza on "wss://one.example"
    When I subscribe to content of simple group pizza for kinds "1,42" with limit 25 and outside relay "wss://outside.example"
    Then relay "wss://one.example" receives a REQ with h "pizza", kinds "1,42", and limit 25
    And relay "wss://outside.example" receives no connections
