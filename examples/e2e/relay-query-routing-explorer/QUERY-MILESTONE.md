# implemented query milestone

the owned relay receives five controlled signed events through `Fava::to(...).publish(...)`: notes from direct, old-follow, and new-follow authors, then the viewer's kind-3 list naming old-follow and its replacement naming new-follow. the replaceable events use one captured base timestamp and `base + 1`; no wait establishes ordering.

one retained `Query<Event>` combines three author branches: `Query::fixed(direct)`, a duplicate `Query::live(direct)`, and keys projected with `flat_map` from the current accepted kind-3 winner. both event leaves use `Query::only_from` for the owned relay. the duplicate fixed/live input demonstrates author deduplication without changing the first result.

the same subscription proves three states:

1. initial: exactly direct + old-follow; the stored new-follow note is excluded;
2. follow replacement: exactly direct + new-follow; old-follow retracts;
3. live author update from direct to old-follow: exactly direct + old-follow + new-follow, because the fixed direct branch remains selected.

output uses `snapshot().accepted().values()`, `QueryValue::value`, `QueryValue::associations`, and `ValueAssociation::accepted_record` to print only role, event id, timestamp, and factual occurrences. source completion comes from `QueryResult::sources` and requires `InitialResponseOutcome::Succeeded`; failures remain errors.

optional relay reads remain read-only and bounded to zero through three explicit `wss://` relays, kind 1, one hour, limit 20, and ten seconds. writes only target the loopback fixture.
