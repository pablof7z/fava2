## 1. Retained operation and transport boundaries

- [x] 1.1 After `uniform-live-observation`, and before integrating query extraction or pure routing into the shared subscriptions/Fava files, define concrete `Relays::read`, `Relays::send` and retained read/send states using `fava-live`. Verify handles and multiple live views identify one operation, snapshot reads do not retain socket resources, and the relay crate imports no subscription/publication owner.
- [x] 1.2 Define the retained relay-document operation and public document/outcome view needed by existing NIP-11/relay-author consumers. Verify successful, failed and missing-document outcomes without a shared connection-state mutex.
- [x] 1.3 Move frame vocabulary and codecs to `fava-relays` and define injected asynchronous transport/write-completion/document contracts there. Keep the WebSocket implementation in `fava-transport-websocket` with dependency toward Relays only. Verify both crates compile and a queued frame is not reported as a completed socket write.
- [x] 1.4 Add a channel-backed deterministic transport fixture and migrate the production WebSocket adapter. Verify explicit connect, write completion, incoming frame, close, failure and document-result control through the same contract.

## 2. Autonomous protocol work

- [x] 2.1 Implement relay-owned connection/read/send/document progress with notifications, I/O readiness and actual backoff/protocol deadlines. Verify complete read/send round trips without effects, manual clock advancement or upstream-demand scanning.
- [x] 2.2 Implement work retention, last-reference teardown, owner shutdown and stale-attempt rejection. Preserve one exact superseded attempt plus one attempt-attributed processed initial response across reconnects. Verify dropping one shared read leaves another active, a live view does not duplicate work, retained final views do not keep sockets or retry tasks alive after shutdown, and EOSE interrupted by pending acceptance is not mistaken for a processed response.
- [x] 2.3 Route incoming events through Events outside relay locks and preserve connection ordering across asynchronous/blocking acceptance. Keep acquisition phase separate from initial-response outcome and process an ordered EOSE boundary after only its preceding events. Verify EOSE while acceptance is pending, invalid input, settled failed/uncertain storage acceptance, later live-event acceptance, and a second connection making progress while the first is blocked.
- [x] 2.4 Move existing explicit authentication/challenge orchestration into relay work without changing consent or session/signing selection. Verify authentication availability wakes without polling, NIP-42 stays out of publications/Events, and late signatures from obsolete attempts are ignored.
- [x] 2.5 Preserve actual write/ACK/refusal/unconfirmed outcomes and existing transport retry decisions. Verify socket loss after a write does not fabricate a reply or mint a new publication identity.

## 3. Retaining consumers and durable recording

- [x] 3.1 Migrate subscription acquisition to retain concrete read/document handles and observe their public states. Remove replaced relay-state trait adapters rather than expose a mutex or create upstream demand-source callbacks. Verify selected-read changes, source ending/failure mapping and existing relay-author behavior. Map `Receiving` only as acquisition and use the current attempt's processed initial-response outcome for success or typed failure.
- [x] 3.2 Migrate the existing publication-delivery attachment to create sends only after committed destination/candidate admission and retain each outcome until delivery recording commits. Verify ACK followed by failed/uncertain delivery recording retains the same send result without a polling retry or a global unbounded receipt queue.
- [x] 3.3 Verify release of a transient view does not remove durable publication intent and shutdown loss of an uncommitted receipt is not reported as nonacceptance. Exercise these cases through the existing publication operations without adding a new retirement/resume policy.

## 4. Remove the old public path

- [x] 4.1 Remove public effects, whole-owner sync, manual clock advancement and transport/authentication completion injection from Relays and Fava. Remove obsolete demand-sync/completion delegation code while keeping the ordinary retaining consumers and durable-record attachment. Verify exact-symbol searches and workspace compilation without a passive-mode alias.
- [x] 4.2 Migrate actual effect-driven tests/examples, including events-lifecycle and relay-auth, to retained operations and the injected transport. Verify a real local-relay scenario and deterministic protocol fixtures need no app relay driver.
- [x] 4.3 Update Cargo/Bazel declarations and run focused relay/transport/subscription/publication tests, `tools/cargow test --workspace --all-targets`, formatting, `tools/bazelw test //:all` and build parity. Record unrelated failures separately.
- [x] 4.4 Update implemented architecture/API documentation for ownership, operation lifetimes and transport dependency direction. Verify no document says Relays reads upstream owner demand, consumers inspect relay internals, or observation supplies this packet's missing retained handles.
