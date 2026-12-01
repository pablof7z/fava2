Feature: Verified streaming downloads with automatic multi-server fallback
  fava-blossom streams downloaded blobs chunk by chunk with incremental SHA-256 verification,
  progress callbacks, cancellation, 401 auth retry, and automatic fallback from URL server to
  explicit hints and lazily to an author's kind 10063 media servers.

  # FR-004, FR-006: 49293/transcript^20 (2026-11-30)
  @FR-004 @FR-006
  Scenario: Downloading streams chunks with incremental SHA-256 verification and progress callbacks
    Given a fava instance connected to mock relay "wss://relay.example"
    And a loopback Blossom server serving a 160 KiB blob in multiple chunks
    When the caller streams that blob by hash from the server with progress tracking
    Then the streamed bytes match the expected blob and SHA-256
    And download progress advanced monotonically across multiple chunks to the full blob size

  # FR-004: 49293/transcript^20 (2026-11-30)
  @FR-004
  Scenario: Download falls back from URL server to explicit server hint and lazily to author kind 10063
    Given a fava instance connected to mock relay "wss://relay.example"
    And a loopback server "url_server" returning HTTP 404
    And a loopback server "hint_server" returning HTTP 500
    And a loopback server "author_server" serving the authentic blob "fallback-payload"
    And the mock relay holds alice's kind 10063 list pointing to "author_server"
    When the caller downloads the blob from a BlossomUrl on "url_server" with explicit hint "hint_server" and author alice
    Then the download succeeds with "fallback-payload"
    And server request order was "url_server", "hint_server", "author_server"

  # FR-005: 49293/transcript^20 (2026-11-30)
  @FR-005
  Scenario: Download resets the stream and falls back when a server returns corrupted bytes
    Given a fava instance connected to mock relay "wss://relay.example"
    And a loopback server "corrupt_server" serving corrupted bytes for the blob "verified-payload"
    And a loopback server "backup_server" serving the authentic blob "verified-payload"
    When the caller streams the blob for "verified-payload" from "corrupt_server" then "backup_server"
    Then the stream emitted a reset to "backup_server" before delivering "verified-payload"

  # FR-005: 49293/transcript^20 (2026-11-30)
  @FR-005
  Scenario: Download fails with all servers failed when every candidate serves corrupted bytes
    Given a fava instance connected to mock relay "wss://relay.example"
    And a loopback server "bad_one" serving corrupted bytes for the blob "strict-integrity"
    And a loopback server "bad_two" serving corrupted bytes for the blob "strict-integrity"
    When the caller collects the blob for "strict-integrity" from "bad_one" then "bad_two"
    Then the download fails with all servers failed recording hash mismatch for both servers

  # FR-002, FR-004: 19589/transcript^549 (2026-08-19), 49293/transcript^20 (2026-11-30)
  @FR-002 @FR-004
  Scenario: Download retries once with kind 24242 auth after a 401 challenge
    Given a fava instance logged in as alice
    And a loopback server "gated_server" requiring kind 24242 get auth for the blob "private-media"
    When the caller collects the blob for "private-media" from "gated_server"
    Then the download succeeds with "private-media"
    And "gated_server" received an unauthenticated GET followed by a verified kind 24242 get auth signed by alice

  # FR-006: 49293/transcript^20 (2026-11-30)
  @FR-006
  Scenario: Cancelling a download stops immediately without contacting remaining fallback servers
    Given a fava instance connected to mock relay "wss://relay.example"
    And a stalled loopback server "stalled_primary" for the blob "cancel-me"
    And a loopback server "unused_backup" serving the authentic blob "cancel-me"
    When the caller starts streaming "cancel-me" from "stalled_primary" then "unused_backup" and cancels mid-stream
    Then the download fails as cancelled
    And "unused_backup" received 0 requests
