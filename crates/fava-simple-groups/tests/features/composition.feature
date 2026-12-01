Feature: Reactive attributed simple-group composition over live follows
  simple_groups_saved_by, simple_groups_admined_by, and simple_groups_membered_by compose with
  OR (union) over live follows, retain person attribution and unknown metadata, isolate relays per
  group handle, and react live when the followed set changes.

  # FR-011: 50739/transcript^1668, ^1926 (2026-11-09)
  @FR-011
  Scenario: Composing bookmarked, admined, and membered groups over live follows uses OR and reacts to unfollows
    Given a reactive composition runtime where owner follows alice and bob on "wss://discovery.example"
    And alice bookmarks saved-only on "wss://red.example" with metadata "Saved room" and administers admin-only on "wss://blue.example" without metadata
    And bob is a member of member-only on "wss://blue.example"
    And posts exist in saved-only, admin-only, member-only, plus a wrong-relay fork of saved-only on "wss://blue.example"
    When I compose the bookmarked-or-admined metadata list and bookmarked-or-admined-or-membered feed
    Then the enriched group list contains "(alice, saved-only, Saved room)" and "(alice, admin-only, none)"
    And the composed feed contains posts "saved-post,admin-post,member-post" and excludes "wrong-fork"
    When owner unfollows alice on "wss://discovery.example"
    Then the enriched group list becomes empty
    And the composed feed contains posts "member-post"
