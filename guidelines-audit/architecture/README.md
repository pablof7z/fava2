# fava2 architecture audit

The source audit covers every first-party Rust package at `c64ee034`, plus the authored Swift, build, and fixture surfaces. `fava-routing` was the initial pilot. Later `fava-repl` client changes fall outside this snapshot. [Package coverage](coverage/README.md) · [Build scope](inventory.md) · [All findings](findings/README.md)

## Reproduced behavior

- Formatting a relay URL can change the address. [Relay URL](findings/foundations/relay-url-text-changes-its-address.md)
- SQLite can exceed a filter limit when it splits the query. [SQLite](findings/storage/sqlite-filter-splitting-multiplies-the-limit.md)
- One feed lane can prevent another from requesting older history. [Feed paging](findings/reading/feed-can-keep-a-boundary-no-relay-can-page.md)
- A custom router can lose its final answer during startup. [Routing](findings/routing/router-close-can-hide-its-last-answer.md)

## Ownership

- Routing retains a setup-only index and duplicates configured-list editing across providers. [Route index](findings/routing/installed-routing-keeps-an-unneeded-route-index.md) · [Router edits](findings/routing/app-and-fallback-copy-the-same-relay-list-edits.md)
- Publication persists unchanged records. [Repeat saves](findings/publication/unchanged-publications-are-saved-again.md)
- More overlaps span filtering, storage, and live state. [Cross-crate findings](coverage/cross-boundary.md)

## Verification

The workspace Bazel run had feed failures and a relay integration timeout. Both affected targets passed isolated reruns. The Swift visibility target was skipped in that configuration. [Feed](coverage/reading.md#verification-and-remaining-questions) · [Relay](coverage/relay.md#checked-behavior-and-remaining-limits) · [Swift](coverage/platform.md#verification-and-limits)
