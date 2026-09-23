## Why

The current Fava2 worktree implements much of `fava2/architecture`, but passing owner tests does not establish the complete app contract: reactive acquisition, source knowledge, publication routing and automatic cross-owner progress still have gaps. This change turns those gaps and the builder addendum into reviewable requirements, while distinguishing existing implementation, missing integration, missing proof and deliberately undecided work.

## What Changes

- **BREAKING** Complete one ordinary `subscribe` path for raw, typed, reactive and local-first results; retire the separate local-first and closed/projected subscription entry points when their replacements land.
- Materialize acquisition for every node of a closed reactive plan, retain exact contributors, expose per-selection relay knowledge and connect relay-author qualification to the actual Relays owner.
- Complete inspectable read and publication Routes: target resolution, progress, per-Router attribution, safe supporting queries and stable read-route replacement.
- Fix publication descriptions at acceptance, retain their Routes, and durably acquire all destination reasons before exposing send demand. Reconstruct discovery without losing previously acquired destinations.
- Make signing, recovery and authentication progress follow current owner state without manual root advancement or a blocked signer holding an owner transition lock.
- Add the addendum's one typed/raw tagging operation and pure reply/repost constructors over complete targets. Keep its unspecified multiple-occurrence hint preference explicitly undecided; no implicit preference is invented here.
- Turn the remaining architecture falsifiers into executable production-assembly scenarios and reconcile documentation with the tested implementation.

## Capabilities

### New Capabilities

- `integrated-reactive-subscriptions`: Closed-plan acquisition, local-first correlation, typed results, structural binding and one subscription lifecycle.
- `subscription-source-knowledge`: Exact per-selection sources, relay coverage/progress, retained Route inspection and relay-author qualification.
- `inspectable-routing`: Pure Router inputs, target-attributed resolution, contribution retention, outbox semantics and atomic read-work replacement.
- `routed-publication-delivery`: Immutable publication routing description, durable destination/reason acquisition and restart behavior.
- `owner-driven-progress`: Signal-driven signing and recovery, effect concurrency and exact authentication completion.
- `typed-event-construction`: Shared typed/raw tags and ordinary builder results for references, replies and reposts.

### Modified Capabilities

None. `openspec/specs/` has no main capability files at this audit. Slice 1's completed change contains `event-store`, `accepted-events` and `retained-subscriptions`; this change extends that baseline without duplicating its lifecycle requirements. Reconcile names if Slice 1 is archived before application.

## Impact

Primarily affects `fava-subscriptions`, `fava-routing`, the four Router crates, `fava-publications`, Accounts/Relays effect integration and `fava` assembly. Protocol constructors affect `fava-simple-groups` and the eventual owner of the shared builder; exact crate placement remains a design choice. Update Cargo/Bazel targets and runnable examples alongside each replacement.

The audit baseline is dirty HEAD `63c9396e96344d80aa4b3d9637ff3dfe20249ad2` on 2026-09-05, including untracked routing and redb crates. Preserve and reconcile that work. `design.md` contains the source-backed gap inventory, baseline test evidence, delivery order and exclusions. Only planning artifacts are created by this proposal.

Fava2 has no external consumer integration. Durable Events and explicit expiry recovery already exist in the current worktree; they need evidence/document reconciliation, not another backend implementation. GC, cancellation, routed-work closure, NIP-67 pagination, extra query operators and foreign-language bindings remain outside this change.
