Feature: Decoding NIP-5D napplet manifests
  fava-napplets decodes NIP-5D manifest events for pinned snapshots (5129), replaceable roots
  (15129), and addressable named applets (35129), enforces core manifest identity rules, preserves
  all original tags, and stays permissive toward unknown or malformed optional tags.

  # FR-001, FR-002, FR-005: 49306/transcript^0, ^22, ^31 (2026-11-30)
  @FR-001 @FR-002 @FR-005
  Scenario: Decoding a kind 35129 named manifest extracts structured metadata and preserves all tags
    Given a kind 35129 manifest event by alice with description "A feed viewer hosted on Nostr" and tags
      | d              | feed-reader                                                      |                                                                  |                                   |
      | x              | 186ea5fd14e88fd1ac49351759e7ab906fa94892002b60bf7f5a428f28ca1c99 |                                                                  |                                   |
      | title          | Feed Reader                                                      |                                                                  |                                   |
      | z              | feed                                                             |                                                                  |                                   |
      | i              | napplet:feed/open                                                | pubkey                                                           |                                   |
      | R              | relay                                                            |                                                                  |                                   |
      | O              | theme                                                            |                                                                  |                                   |
      | server         | https://blossom.example.com/                                     |                                                                  |                                   |
      | icon           | ae7a3bd1a3fa9d824d0e64a6f57fe6cb4dd80c423786b6a2ecb94d587c94c75a | image/png                                                        |                                   |
      | screenshot     | x 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef | m image/png                                                      | alt Main view                     |
      | preview        | x 1111111111111111111111111111111111111111111111111111111111111111 | m video/mp4                                                      | duration 8.5                      |
      | source         | https://github.com/example/feed-reader                           |                                                                  |                                   |
      | source-commit  | 0123456789abcdef0123456789abcdef01234567                         |                                                                  |                                   |
      | source-archive | https://example.com/feed-reader.tar.gz                           | 2222222222222222222222222222222222222222222222222222222222222222 | application/gzip                  |
    When the event is decoded as a napplet manifest
    Then decoding succeeds
    And the decoded manifest has kind "named"
    And the decoded manifest has identifier "feed-reader"
    And the decoded manifest has artifact hash "186ea5fd14e88fd1ac49351759e7ab906fa94892002b60bf7f5a428f28ca1c99"
    And the decoded manifest has title "Feed Reader"
    And the decoded manifest has description "A feed viewer hosted on Nostr"
    And the decoded manifest has required capabilities "relay"
    And the decoded manifest has optional capabilities "theme"
    And the decoded manifest has archetypes "feed"
    And the decoded manifest advertises intent "napplet:feed/open" with params "pubkey"
    And the decoded manifest has Blossom server hints "https://blossom.example.com"
    And the decoded manifest has an icon with hash "ae7a3bd1a3fa9d824d0e64a6f57fe6cb4dd80c423786b6a2ecb94d587c94c75a" and MIME "image/png"
    And the decoded manifest has 1 screenshot and a preview video
    And the decoded manifest has source "https://github.com/example/feed-reader" and commit "0123456789abcdef0123456789abcdef01234567" and a source archive
    And the decoded manifest preserves all 14 original tags

  # FR-001, FR-002: 49306/transcript^0, ^22 (2026-11-30)
  @FR-001 @FR-002
  Scenario: Decoding a kind 15129 root manifest extracts the artifact hash with no identifier
    Given a kind 15129 manifest event by alice with description "Author root napplet" and tags
      | x     | 186ea5fd14e88fd1ac49351759e7ab906fa94892002b60bf7f5a428f28ca1c99 |
      | title | Alice Root                                                       |
    When the event is decoded as a napplet manifest
    Then decoding succeeds
    And the decoded manifest has kind "root"
    And the decoded manifest has no identifier
    And the decoded manifest has artifact hash "186ea5fd14e88fd1ac49351759e7ab906fa94892002b60bf7f5a428f28ca1c99"
    And the decoded manifest has title "Alice Root"

  # FR-001, FR-002: 49306/transcript^0, ^22 (2026-11-30)
  @FR-001 @FR-002
  Scenario: Decoding a kind 5129 snapshot manifest extracts the artifact hash and lineage coordinates
    Given a kind 5129 manifest event by alice with description "Pinned release v1" and tags
      | x | 186ea5fd14e88fd1ac49351759e7ab906fa94892002b60bf7f5a428f28ca1c99 |
      | a | 35129:{alice}:calendar                                           |
      | A | 15129:{alice}:                                                   |
    When the event is decoded as a napplet manifest
    Then decoding succeeds
    And the decoded manifest has kind "snapshot"
    And the decoded manifest has no identifier
    And the decoded manifest has artifact hash "186ea5fd14e88fd1ac49351759e7ab906fa94892002b60bf7f5a428f28ca1c99"
    And the decoded manifest has parent coordinate "35129:{alice}:calendar"
    And the decoded manifest has root coordinate "15129:{alice}:"

  # FR-001: 49306/transcript^0, ^22 (2026-11-30)
  @FR-001
  Scenario: Rejecting events that violate NIP-5D kind, artifact hash, or identifier rules
    When the following invalid manifest cases are decoded
      | case                      | kind  | d         | x                                                                |
      | non-manifest kind         | 1     |           | 186ea5fd14e88fd1ac49351759e7ab906fa94892002b60bf7f5a428f28ca1c99 |
      | missing artifact hash     | 35129 | calendar  |                                                                  |
      | non-hex artifact hash     | 35129 | calendar  | not-a-sha256-hash                                                |
      | named kind missing d tag  | 35129 |           | 186ea5fd14e88fd1ac49351759e7ab906fa94892002b60bf7f5a428f28ca1c99 |
      | root kind with d tag      | 15129 | unexpected| 186ea5fd14e88fd1ac49351759e7ab906fa94892002b60bf7f5a428f28ca1c99 |
      | snapshot kind with d tag  | 5129  | unexpected| 186ea5fd14e88fd1ac49351759e7ab906fa94892002b60bf7f5a428f28ca1c99 |
    Then every invalid manifest case is rejected with a parse error

  # FR-002: 034e23e7 (2026-09-02), 6f0b5ae4 (2026-09-03), 49306/transcript^22 (2026-11-30)
  @FR-002
  Scenario: Permissive decoding preserves unknown tags, accepts empty content, and ignores malformed optional tags
    Given a kind 35129 manifest event by alice with description "" and tags
      | d          | notes                                                            |           |
      | x          | 186ea5fd14e88fd1ac49351759e7ab906fa94892002b60bf7f5a428f28ca1c99 |           |
      | icon       | ae7a3bd1a3fa9d824d0e64a6f57fe6cb4dd80c423786b6a2ecb94d587c94c75a | image/svg+xml |
      | screenshot | m image/png                                                      |           |
      | source     | file:///etc/passwd                                               |           |
      | x-future   | draft-v2                                                         |           |
    When the event is decoded as a napplet manifest
    Then decoding succeeds
    And the decoded manifest has description ""
    And the decoded manifest has no icon, no screenshots, and no source
    And the decoded manifest retains the raw tag "x-future" with value "draft-v2"
