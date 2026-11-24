# The Swift experiment can close a request before sending it

**Reproduced through the experimental public interface.** `RelayRequests` starts a task for a
due batch and clears its deadline before writing. It records a request as sent before awaiting
the injected transport. While that write is suspended, cancellation can start another batch,
which sends a close for the same ID. The actor protects subscriptions while planning a batch.
It does not order two tasks across the suspended send. Production `fava-relay` awaits each write
pass in its one connection loop.
[Swift scheduling and output](../../../../spikes/native-relay-contract/swift/Sources/NativeRelay/RelayRequests.swift#L104-L150) ·
[Rust connection loop](../../../../crates/fava-relay/src/relay.rs#L1014-L1047) ·
[Shared contract decisions](../../../../docs/specs/native-contract-experiment.md#L48-L61)

In a temporary Swift package using the checked-in `RelayRequests.swift`, a manual clock and an
actor transport, the request send stopped at a continuation before recording its message. The
close send recorded immediately. The driver opened a request, advanced to 5 ms, waited for the
transport's request barrier, canceled its holder, advanced to 10 ms, and awaited `settle()`.
Only then did it resume the first send and wait for its completion. The transport recorded
`close(id: "swift-1")` followed by `request(id: "swift-1", ...)`. The canonical four scenarios
all still pass. Their recording transport appends every message synchronously and cannot
exercise this overlap. [Canonical recording transport](../../../../spikes/native-relay-contract/swift/Sources/RelayScenarios/Runner.swift#L4-L25)

**Keep or cut.** Keep the result scoped to the experiment. If the next experiment promises
ordering with suspending transport writes, give one writer the queued batches and add a scenario
that holds the first send while cancellation arrives. The test transport should control when
the write completes. Ordering belongs in the implementation rather than a behavior added to
the scenario runner.
