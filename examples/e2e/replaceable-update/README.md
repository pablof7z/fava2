# Replaceable update: one chosen base, one Publication

A protocol update consumes the `EventRecord` the app is already showing and returns one complete `EventBuilder`. Publications never fetches another base or interprets the protocol.

```rust
// Illustrative only.
let follow_lists = fava.subscribe(
    follows::follow_list(CurrentAccount::key()).from([relay.clone()]),
);
let current = follow_lists.current().result[0].clone();
let update = follows::add(current.record(), bob);
let publication = fava
    .with_account(current.record().event().pubkey)
    .to([relay])
    .publish(update)
    .await?;
```

The constructor preserves the source event's content, unrelated tags, malformed rows and duplicates it does not own, while applying only the follow-list change. Selecting the source author keeps the same replaceable coordinate. Another account would create that account's independent kind `3` event.

The fixture sequence is:

```text
accepted event A is the current follow list
→ the app builds complete update U from A
→ Publications durably accepts U
→ U is signed and accepted by Events as event id u
→ remote event B with a later NIP-01 ordering key becomes current in Events
→ Publication U keeps exactly event id u and continues its exact delivery
→ no protocol callback runs and no successor event is created
→ incorporating B requires the app to build and publish another update
```

A crash before signing restores the same complete builder from `PublicationStore`; no protocol package or interpreter is needed during recovery. Explicit `to([relay])` still bypasses Routing.

The design fails if Publications looks up a newer winner, stores an opaque operation, asks the app to register protocol behavior, changes `u`, withdraws its delivery because B arrived, or produces a second event under the same `PublicationId`.
