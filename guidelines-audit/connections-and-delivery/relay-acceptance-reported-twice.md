# One relay acceptance enters the event store twice

**Confirmed duplicate handoff.** When a relay accepts a publication, `fava-relay` forwards the
event with that relay to `fava-events`. It also answers `fava-publications`, which records its
receipt and forwards the event with the same accepting relay. `fava` wires both paths to the
same event owner.

The two crates have separate jobs. The relay hears and reports what happened. The publication
records the answer to a particular intent. One acceptance makes the event owner handle the same
event and relay through both paths. `fava-events` merges repeated facts before notifying readers.
[Relay answer handling](../../crates/fava-relay/src/relay.rs#L1434)
[Publication answer handling](../../crates/fava-publications/src/lib.rs#L1080)
[Publication event emission](../../crates/fava-publications/src/lib.rs#L807)
[Assembly of both paths](../../crates/fava/src/lib.rs#L184)

## Advice

Choose one live path for a relay's acceptance to become event history. Keep publication receipts
and restored history available for their own jobs. Check direct low-level sends, app publications
and restart separately when choosing the owner. Constitution II calls for one writer of this fact.
