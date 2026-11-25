# fava2 ownership and coupling

## Assembly and lifetime

- A single builder bundle gives reads access to publication delivery and publication
  builders access to reading owners. Give each operation the owners it calls.
  [Builder dependencies](findings/assembly/builders-hold-unrelated-owners.md)
- Options applied after `Fava::new` leave earlier clones with the old recent-check owner
  or no encryption store. Build the shared owners before passing handles to routers.
  [Split configuration](../connections-and-delivery/setup-splits-shared-owners.md)
- An installed outbox router holds its installer alive through a strong reference. It needs
  a read handle for relay lists that does not keep the whole library alive.
  [Outbox lifetime](../connections-and-delivery/outbox-keeps-fava-alive.md)
- Routing keeps updating a route index after its only reader has run during installation.
  The app and fallback providers also copy the same configured-list edits. Stop indexing
  after installation and share the edit operation while leaving relay choices with each provider.
  [Router index](findings/routing/installed-routing-keeps-an-unneeded-route-index.md) ·
  [List edits](findings/routing/app-and-fallback-copy-the-same-relay-list-edits.md)

## Event policy and readers

- `fava-events` chooses which events a deletion removes, but storage receives the
  raw deletion and interprets its marker changes in the shared cache and each backend.
  Keep one write operation carrying the already-decided edits.
  [Deletion policy](../events-and-reading/deletion-rules-travel-with-the-raw-event.md)
- `fava-event-store` and `fava-observations` implement the same pure relay visibility
  check. Share it while keeping live membership state in `fava-observations`.
  [Relay visibility](findings/storage/stored-and-live-reads-repeat-relay-admission.md)
- `fava-profile` adds version selection after the shared read, with a different rule
  for equal timestamps. Decode the selected profile in the protocol crate and keep one
  version rule. [Profile selection](../primitives-and-protocols/profile-chooses-its-own-newest-event.md)
- `fava-feed` copies every field from a relay filter into a live filter. A new field can
  work in ordinary reads and vanish from older pages. Let the filter type own conversion
  and keep page range, limit, and relay selection in the feed.
  [Filter reconstruction](../events-and-reading/feed-copies-every-filter-field.md)

## Routing and delivery

- `fava-relay` and `fava-publications` both send the same accepted event and relay
  to `fava-events`. Report the event through one path and keep publication receipts separate.
  [Duplicate delivery](../connections-and-delivery/relay-acceptance-reported-twice.md)
- Publication retry uses a second acceptance flag alongside the receipt. The owner
  also saves a route’s destinations and completion in separate steps. Derive retry
  from the receipt and commit both parts of a route answer together.
  [Retry state](findings/publication/retry-uses-a-second-answer-fact.md) ·
  [Route updates](findings/publication/one-routing-answer-is-committed-in-two-parts.md)
- The outbox and fallback routers both prevent narrowing an author filter when it
  has a limit. Share that filter-shaping decision. Each router keeps its selection
  of destinations. [Filter shaping](findings/cross-boundary/two-routers-decide-when-to-narrow-a-filter.md)
- The REPL copies effective subscription settings and recreates the effects of
  cache skipping. Remove the duplicate display state or read the effective settings
  from the owner. [REPL subscription settings](../examples-and-proof/terminal-repeats-subscription-settings.md)

[Findings by component](findings/README.md) · [Package coverage](coverage/README.md)
