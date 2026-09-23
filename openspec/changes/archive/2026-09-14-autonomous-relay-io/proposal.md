## Why

retaining relay work should be enough to make it run. moving the old effect drain inside Relays while giving it subscription/publication handles would only reverse the coupling; the missing primitive is a retained read/send operation with its own readable protocol state.

## What Changes

- **BREAKING** introduce `Relays::read` and `Relays::send`, returning retained `RelayRead` and `RelaySend` handles, plus `Relays::document` for retained NIP-11 document results. handles and their live views observe the same work through `snapshot()` / `live()`; connections, frames, deadlines and teardown run inside Relays.
- callers explicitly submit concrete relay work. Subscriptions retains read handles; the existing publication-delivery attachment retains send handles. Relays never pulls query/publication demand through owner references, closures or demand-source traits.
- define transport/frame contracts in `fava-relays`; `fava-transport-websocket` implements them. Fava injects the concrete transport. Relays does not depend on its concrete implementation crate.
- accept incoming events through the shared Events owner. distinguish invalid input from store failure; record actual EOSE without letting it overtake preceding acceptance or conceal failed acceptance.
- preserve explicitly selected authentication/signing through the existing binding. NIP-42 construction and connection/challenge sequencing belong to Relays; no session, consent or signing-admission redesign is introduced.
- keep terminal send results on retained send handles until the existing durable-delivery attachment records them. stopping wire work is not deleting durable publication intent. no global unbounded receipt queue or new publication cutoff is introduced.
- **BREAKING** migrate consumers and remove the public effect drain, completion-injection methods and manual clock advancement. Subscriptions reads retained relay operation/document views, never a shared mutable relay implementation.

## Capabilities

### New Capabilities

- `autonomous-relay-execution`: retained protocol reads/sends, autonomous transport progress and inspectable outcomes without caller pumping or cross-owner state inspection.

### Modified Capabilities

none. this packet owns the retained relay handles; they are not deferred to observation or to the old monolithic change.

## Impact

relay and WebSocket crates, Fava assembly, subscription relay acquisition, the existing publication-delivery attachment, tests, examples and Cargo/Bazel declarations. Relays depends on the common observation primitive and the existing Events/signing boundary, not on Subscriptions, Publications, routing or the concrete WebSocket implementation. Fava supplies the concrete dependencies.

prerequisite: `uniform-live-observation`. integrate this packet before query extraction and pure routing: it supplies the retained document operation and truthful read/acceptance history those later adapters consume. the current subscription executor can retain concrete relay handles, so this ordering is acyclic and serializes edits to subscriptions and Fava. store formats, public scope choices, publication completion/removal/recovery policy and session bindings are unchanged by this packet.
