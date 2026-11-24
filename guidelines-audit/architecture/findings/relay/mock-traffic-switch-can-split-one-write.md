# Mock traffic switching can split one write between observers

**Confirmed contract difference in test support.** `TransportConnection::on_traffic` promises
to switch both directions and finish an active write first. `fava-transport-websocket` applies
that rule by retaining the old observer until a queued write completes. In
`fava-transport-mock`, the write start and finish look up the callback independently, and
`on_traffic` swaps it immediately. A test can therefore hear the start at one callback and the
finish at another. The stepped-write connection-end path also returns an error without a
`SendFailed` callback after a start has been reported. The mock's existing traffic test only
checks that an incoming event appears.
[Shared contract](../../../../crates/fava-relay/src/transport.rs#L77-L106) ·
[Production switch](../../../../crates/fava-transport-websocket/src/connection.rs#L132-L173) ·
[Production write completion](../../../../crates/fava-transport-websocket/src/connection.rs#L204-L236) ·
[Mock callback lookup](../../../../crates/fava-transport-mock/src/lib.rs#L310-L325) ·
[Mock write and switch](../../../../crates/fava-transport-mock/src/lib.rs#L703-L761) ·
[Mock coverage](../../../../crates/fava-transport-mock/src/lib.rs#L907-L940)

**Advice.** Exercise traffic switch timing in the production loopback tests. Use the mock to
check callers against only the behavior the mock promises. If it keeps advertising the same
traffic contract, have its session own a write's start and result under one observer and make
the switch acknowledgment honor that ownership. The mock needs no socket-task machinery.
