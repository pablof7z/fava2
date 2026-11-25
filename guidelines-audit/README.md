# fava2 code audit

The audit covered every first-party Rust package, plus Swift code and tooling. Routing was
the pilot. The review also examined event ingestion and storage, feeds, relay connections,
publication, protocols, platform bindings, fixtures, and the REPL.
[Coverage](architecture/coverage/README.md) · [Routing pilot](architecture/routing-pilot.md)

## Findings that matter most

- **One relay can strand another relay’s history.** A feed lane at its lower time bound
  still sets the shared paging boundary after it can no longer fetch. Reproduced with two
  mock relays. Use the same eligibility decision for choosing the
  boundary and building the next request.
  [Feed paging](architecture/findings/reading/feed-can-keep-a-boundary-no-relay-can-page.md)
- **SQLite applies one filter’s limit to every split.** A direct store read returned two
  rows for `limit(1)`. The event cache still applies its own limit. The SQLite adapter
  needs to honor the storage contract across the merged result.
  [SQLite limits](architecture/findings/storage/sqlite-filter-splitting-multiplies-the-limit.md)
- **Formatting a relay URL can change its address.** Two equal relay keys rendered to
  different paths. The WebSocket transport uses that text to connect. The reproduction
  checked parsing and formatting without opening a connection.
  [Relay URL](architecture/findings/foundations/relay-url-text-changes-its-address.md)
- **A closing router can lose its final answer.** A custom router reproduced an empty
  route after writing its answer during startup and closing. No built-in router was
  found to use that sequence. Let the route consume a pending update before it drops the
  closed cursor. [Route startup](architecture/findings/routing/router-close-can-hide-its-last-answer.md)
- **Installing the outbox router keeps the library alive.** The router owns a strong
  handle to the library that owns it, even before an app starts a read or publication.
  Give the router the read operation it needs without
  ownership of the library. [Outbox lifetime](connections-and-delivery/outbox-keeps-fava-alive.md)
- **Storage backends interpret deletion policy.** The event layer and storage share a
  parser, but the write still requires each backend to derive the marker changes from a
  raw deletion event. Pass the concrete edits through the existing write operation.
  [Deletion ownership](events-and-reading/deletion-rules-travel-with-the-raw-event.md)

The broader audit used `c64ee034`. Later REPL changes fall outside that review.
[Inventory](architecture/inventory.md) · [Test results](architecture/README.md)

## Browse the findings

- [Architecture findings](architecture/findings/README.md)
- [Connections and delivery](connections-and-delivery/README.md)
- [Events and reading](events-and-reading/README.md)
- [Primitives and protocols](primitives-and-protocols/README.md)
- [Examples, packaging, and tests](examples-and-proof/README.md)
- [Documentation that misstates behavior](decisions/README.md)
