Feature: Listing and deleting blobs on a Blossom server
  fava-blossom supports BUD-02 blob listing (with since/until filters and 401 auth retry) and
  authenticated blob deletion via kind 24242 authorization.

  # FR-002, FR-007: 49293/transcript^20 (2026-11-30)
  @FR-002 @FR-007
  Scenario: Listing blobs forwards since and until filters and retries with kind 24242 auth on 401
    Given a fava instance logged in as alice
    And a loopback Blossom list server requiring kind 24242 list auth and returning 2 blobs for alice
    When alice lists blobs on that server with since 1000 and until 2000
    Then the list request succeeds with 2 descriptors
    And the list server received since=1000 and until=2000 and a verified kind 24242 list auth signed by alice

  # FR-002, FR-007: 49293/transcript^20 (2026-11-30)
  @FR-002 @FR-007
  Scenario: Deleting a blob sends a signed kind 24242 delete authorization event
    Given a fava instance logged in as alice
    And a loopback Blossom delete server accepting authenticated DELETE requests
    When alice deletes the blob "delete-me" on that server
    Then the delete request succeeds
    And the delete server received a verified kind 24242 delete auth signed by alice for "delete-me"
