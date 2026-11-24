# fava-relay shares duplicate sends the user said did not need special handling

**Confirmed tension with the user's simplification ruling.** When two sends of one event overlap
on one relay, `fava-relay` puts them in a shared entry and writes the event once. It tracks the
callers separately so each keeps its own progress and receives the applicable reply. The user
rejected special handling for repeated publishing because receiving the same signed event twice
has the same effect as receiving it once.

Separate publications still have separate receipts. Sharing the write requires tracking attempts,
cancellation and late replies for each caller. The current relay specification describes the
sharing as an implementation assumption.
[Human decision](../../docs/specs/relays.md#L572)
[Current assumption](../../docs/specs/relays.md#L1258)
[Shared send entry](../../crates/fava-relay/src/relay.rs#L582)
[Expectations for independent progress](../../crates/fava-relay/tests/relay.rs#L338)

## Advice

Compare the current machinery with independent sends sharing only the connection. The relay
answers by event ID, so some bookkeeping for replies may still be the simpler implementation.
Remove the separate promise to coalesce writes unless it earns its place. Keep independent
publication receipts and the ordinary relay answer. Constitution I and IV apply.
