# WebSocket write completion has two copies

**Confirmed duplicate procedure.** The WebSocket writer has two ways to finish a send. When
monitoring is being switched, it waits for the send under the old observer and returns to choose
the next observer. Without a switch, it waits for the same send and goes on processing commands.
Both branches then independently report the result to the observer, reply to the writer's caller,
and stop the session on failure. A change to what completion means must touch both copies.
[Switch and ordinary completion](../../../../crates/fava-transport-websocket/src/connection.rs#L204-L236) ·
[In-flight switch case](../../../../crates/fava-transport-websocket/src/connection/tests.rs#L250-L333)

**Advice.** Keep the two distinct wait outcomes and one completion step. The no-monitor path
still needs no optional callback lookup, and a partial socket write must still finish before
switch acknowledgment. The existing monitoring design deliberately makes those two guarantees.
