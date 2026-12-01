Feature: Kind 24242 authorization and single-server streaming uploads
  fava-blossom constructs BUD-01/BUD-02 kind 24242 authorization drafts signed through fava's
  single signing door and streams uploads to one Blossom server with progress callbacks and
  cancellation.

  # FR-002: 19589/transcript^549 (2026-08-19), 49293/transcript^20 (2026-11-30)
  @FR-002
  Scenario: Building kind 24242 authorization drafts for upload, get, list, and delete
    Given a blob payload "authorize-me" and expiration timestamp 1700000300
    When kind 24242 authorization drafts are built for upload, get, list, and delete
    Then every authorization draft has kind 24242 and expiration "1700000300"
    And the upload, get, and delete drafts carry their verb tag and matching x hash tag
    And the list draft carries verb tag "list" and no x hash tag

  # FR-002, FR-003: 9256/transcript^3 (2026-06-03), 16369/transcript^606 (2026-07-11), 49293/transcript^20 (2026-11-30)
  @FR-002 @FR-003
  Scenario: Streaming uploads from memory and from a file send kind 24242 auth and report progress
    Given a fava instance logged in as alice
    And a loopback Blossom upload server accepting authenticated PUT uploads
    When alice uploads in-memory bytes "hello blossom" as "text/plain" with progress tracking
    Then the upload succeeds with matching sha256, size, and mime type "text/plain"
    And the upload server received a verified kind 24242 upload auth event signed by alice
    And upload progress reached the full payload size
    When alice uploads a 200 KiB file as "application/octet-stream" with progress tracking
    Then the upload succeeds with matching sha256, size, and mime type "application/octet-stream"
    And the upload server received a verified kind 24242 upload auth event signed by alice
    And upload progress reported multiple monotonic chunks up to the full payload size

  # FR-003: 49293/transcript^20 (2026-11-30)
  @FR-003
  Scenario: Cancelling an upload stops promptly with a cancelled error
    Given a fava instance logged in as alice
    And a stalled loopback Blossom upload server
    When alice starts a streaming upload and cancels its token mid-transfer
    Then the upload fails as cancelled
