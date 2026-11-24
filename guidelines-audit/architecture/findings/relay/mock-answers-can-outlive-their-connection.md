# Mock answers can outlive their connection

**Confirmed ownership mismatch in test support.** An automatic answer queue is created per
connection in `fava-transport-mock`. Its worker receives a weak reference to the mock relay, not
the connection it is answering. Each later delivery looks up the relay's current session again.
Opening a replacement connection changes that lookup while the old worker may still have
queued work. One old request's stored events and end marker can therefore be delivered through
different connection objects. `Writer::close` marks the old connection closed and wakes writes,
but it does not stop that worker or take the incoming sender the way `MockRelay::disconnect`
does. The actual WebSocket reader holds the incoming channel for its own session throughout.
[Queue and session setup](../../../../crates/fava-transport-mock/src/lib.rs#L147-L171) ·
[Answer worker](../../../../crates/fava-transport-mock/src/lib.rs#L342-L355) ·
[Current-session lookup](../../../../crates/fava-transport-mock/src/lib.rs#L435-L458) ·
[Request answer](../../../../crates/fava-transport-mock/src/lib.rs#L506-L546) ·
[Mock writer close](../../../../crates/fava-transport-mock/src/lib.rs#L727-L732) ·
[Production reader](../../../../crates/fava-transport-websocket/src/connection.rs#L240-L299)

**Advice.** Keep a mock automatic answer with the session that received its request. Give that
session one close procedure shared by both close entry points. Keep explicit test replies
addressed to the current session as their operation promises. This audit traced the source path
and did not attribute any observed test failure to it.
