# combined API checks

these are compile/type and small deterministic-model checks, not a production-runtime test plan.

- one `Fava` builds with heterogeneous router factories, grouped stores, an ordered auth-policy array, and one capturing publication-completion function.
- `fava.scoped(Scope { ... })` is the configuration call. its query/publish methods share that Fava rather than constructing a second owner.
- one combined example uses real Nostr relay URLs, public keys, event builders, and signed events where those types cross the proposed boundary.
- `kinds([1])` works without an incidental numeric-type annotation.
- an array of author-producing queries accepts a live optional selected public key and a fixed public key; both remain the same composable query type. a missing selected identity does not remove the fixed branch.
- nested query scopes stay independent of the outer scope.
- omission and an explicit empty relay set remain distinguishable. exact Rust field spelling must be justified by compiler output, not copied from pseudocode.
- `with_session` and `scoped` compose without losing identity or scope. creating a publish future fixes its author before its first poll.
- read-only unsigned submission fails before queueing, unlike a supported signer that is temporarily unavailable.
- completion counts distinct accepted relays. automatically routed completion waits for a finished current router result; explicit single-relay targeting can use its sole success. rebuilding supplies the current app-wide callback rather than recovering a serialized closure.
- pending draft and accepted event remain different result cases. signed events are not manufactured merely to satisfy a type signature.
- `snapshot` and `live` agree on their value types. do not call a manually driven model proof of wakeup safety, real reactive execution, disk recovery, or network delivery.
- custom routers/stores/auth policies remain usable. native custom auth implementations need no explicit boxed-future return; private erasure can support the heterogeneous array. record app-visible boxing, type annotations, conversions, or generic bounds rather than hiding them in the demo.
- parent integration candidate: an ordinary app function should be able to accept `&Fava` without naming backend or closure types. the assembly spike's `Fava<Stores<E, P>>` needs reconciliation with that goal; configuration marker traits do not prove a complete real storage API.
- no per-item callback-restoration system, automatic age-expiry acquisition, conflict handling, pagination, or NIP-29 previous-reference machinery is introduced.

new types, defaults, and method spellings introduced by a spike are candidate findings until reconciled into the design. a passing independent spike is insufficient if its types cannot coexist in one example.
