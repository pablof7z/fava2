# fava2 architecture findings

- **Assembly gives operations owners they never use.** Both builders retain subscriptions,
  observations, and publications. A feed keeps publication delivery alive through its read
  builder. Set up each owner once, then give each builder only the owners it calls. Today,
  options set after construction can also leave a router’s clone using different owners
  from the app. [Builder dependencies](architecture/findings/assembly/builders-hold-unrelated-owners.md) ·
  [Split configuration](connections-and-delivery/setup-splits-shared-owners.md)
- **The outbox router owns the library that installed it.** Both strong references survive
  the final app handle, even with no reads or publications open. Let the router use ordinary
  subscriptions without owning the library.
  [Outbox lifetime](connections-and-delivery/outbox-keeps-fava-alive.md)
- **Event policy crosses into storage and reading.** Deletion writes make each backend
  interpret a raw event to decide marker changes. The cache and observation layer also
  independently decide which relay facts make an event visible. Pass interpreted deletion
  edits to storage and share the relay visibility rule.
  [Deletion policy](events-and-reading/deletion-rules-travel-with-the-raw-event.md) ·
  [Relay visibility](architecture/findings/storage/stored-and-live-reads-repeat-relay-admission.md)
- **Relay acceptance has multiple owners.** One answer reaches `fava-events` through both
  the relay and publication paths. Publication retry also keeps a separate acceptance flag
  that can diverge from its receipt. Report accepted events through one path and derive
  retry from the receipt. [Duplicate delivery](connections-and-delivery/relay-acceptance-reported-twice.md) ·
  [Retry state](architecture/findings/publication/retry-uses-a-second-answer-fact.md)
- **Rules get rebuilt in their consumers.** `fava-profile` picks a second current event
  using a different tie-breaker. The outbox and fallback routers separately decide when
  an author filter can be narrowed. Keep event selection in the shared read, and share the
  narrowing rule while leaving destination choices with the routers.
  [Profile selection](primitives-and-protocols/profile-chooses-its-own-newest-event.md) ·
  [Filter shaping](architecture/findings/cross-boundary/two-routers-decide-when-to-narrow-a-filter.md)

[Architecture findings](architecture/README.md) ·
[Connections and delivery](connections-and-delivery/README.md) ·
[Events and reading](events-and-reading/README.md) ·
[Primitives and protocols](primitives-and-protocols/README.md) ·
[Examples and packaging](examples-and-proof/README.md) ·
[Documentation conflicts](decisions/README.md) ·
[Package coverage](architecture/coverage/README.md) ·
[Obsidian Base](Findings.base) ·
[Issues table](Issues.base)
