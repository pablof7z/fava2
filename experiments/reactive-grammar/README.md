# Reactive grammar experiment

## Status

Retained lifecycle experiment. It validates the scoped `current()` plus
`changed()` composition and opening-race behavior; it is not a production slice
or proof of the complete Query language.

## Question

Can one retained `Subscription` react coherently to Accounts and Events through
the same public `current()` plus `changed()` grammar, without app-managed child
subscriptions, notification payload state, polling, or copied owner state?

## Rationale

Reactive composition is the smallest useful test of Fava's proposed shape. It
exercises multiple owners and a changing dependency graph without involving
signing, persistence, routing, WebSockets, authentication, or protocol-specific
behavior.

If this interaction is awkward, the problem is foundational. Adding the later
owners would only hide it under more machinery. If it works, Accounts, Events,
Subscriptions, Routers, and external applications gain one common consumer
model.

## Hypothesis

A reactive account value and an event selection can be nodes in one closed
Query. The app opens one Subscription, reads one complete current result, and
waits on one wake-only signal. Changing the current account or accepting a
matching Event advances that same handle to another coherent revision.

## Scope

In scope:

- Fava assembly with no domain state of its own;
- Accounts with Alice, Bob, and one current account;
- Events with a deterministic in-memory store;
- a minimal closed Query containing a current-account input and an event
  selection;
- one synchronous `Subscription` handle;
- complete revisioned snapshots and wake-only signals;
- deterministic interleavings around Subscription opening and owner changes;
- destroying and rebuilding Subscriptions from current Accounts and Events
  levels.

Out of scope:

- Publications and pending local projections;
- relay acquisition and source state;
- Routing and Routers;
- protocol projections and the full Query language;
- persistence across process restart;
- performance optimization.

## Target interaction

Illustrative target only; this is not a claim that these exact names exist.

```rust
let authors = CurrentAccount::key();
let notes = fava.subscribe(
    Query::events()
        .kinds([Kind::TextNote])
        .authors(authors),
);

render(notes.current());

fava.switch_account(bob);
notes.changed().await;
render(notes.current());
```

The app never extracts a key from Accounts and opens a replacement Query. The
current-account value remains part of the retained Query graph.

## Scenario

1. Events contains one Alice note and one Bob note.
2. Alice is current.
3. Opening the Subscription returns synchronously with the Alice result.
4. Bob becomes current.
5. The same Subscription commits one coherent revision containing the Bob
   result, then wakes its signal.
6. A second Bob note is accepted by Events.
7. The same Subscription commits another coherent revision.
8. Repeat opening while an Accounts or Events transition is deliberately held
   around the snapshot boundary. The change must be reflected either in the
   initial revision or a later signalled revision; it must not be lost.
9. Destroy Subscriptions, recreate it from the current Accounts and Events
   levels, and reopen the same Query. Its result must equal the previous current
   result without replaying notification history.

## Success criteria

- **S-1 — One handle:** the app retains one Subscription for the entire
  scenario.
- **S-2 — One consumer grammar:** Accounts and Events are consumed through
  complete current values and wake-only signals, not consumer-specific doors.
- **S-3 — Structural reactivity:** current account participates as a named,
  closed Query value rather than a special subscription mode or callback.
- **S-4 — Coherent revisions:** every visible Subscription revision contains a
  fully evaluated result for one coherent set of captured owner revisions.
- **S-5 — Wake after commit:** `changed()` wakes only after the next complete
  Subscription revision is current.
- **S-6 — No missed opening race:** every seeded opening/change interleaving
  converges to the latest current owner levels.
- **S-7 — Rebuildable owner:** rebuilding Subscriptions from current public
  levels produces the same answer without notification replay or foreign
  mutable state.
- **S-8 — Local mutation:** only Accounts changes account truth, only Events
  changes accepted-event truth, and only Subscriptions changes Subscription
  truth.

## Failure criteria

- **F-1:** the app must reopen or replace the Subscription after an account
  change.
- **F-2:** a notification payload is required to reconstruct the next result.
- **F-3:** Subscriptions persists or mutates a second copy of current-account or
  accepted-event truth.
- **F-4:** current account requires a bespoke path that ordinary reactive Query
  values cannot use.
- **F-5:** an app or owner polls, sleeps, or waits for global quiet to discover
  a change.
- **F-6:** an opening race can leave `current()` stale without a pending wake.
- **F-7:** an app observes a partially reevaluated result, such as Bob as the
  current account with Alice's final selection.
- **F-8:** recreating Subscriptions requires its old notification log or private
  Accounts or Events state.

## Evaluation metrics

| Metric | Measurement | Target |
|---|---|---:|
| Retained app Subscription handles | Count in the scenario | 1 |
| App resubscribe/rebuild calls after opening | Trace and source inspection | 0 |
| Public reactive consumer grammars | Inventory of owner read/wake shapes | 1 |
| Consumer-specific current-account paths | Public API inventory | 0 |
| Polling or reconciliation timers | Static inspection and runtime trace | 0 |
| Foreign owner-state writes | Instrumented owner mutation log | 0 |
| Incoherent visible revisions | Assertions over every emitted revision | 0 |
| Lost changes across opening schedules | Deterministic schedule suite | 0 |
| Rebuild mismatches | Before/after current-state comparison | 0 |
| Visible revisions per sequential upstream commit | Revision trace, each commit observed before next | 1 settled revision |

Record the number of deterministic schedules and their seeds. A claim of zero
lost changes is valid only for the recorded suite. The "1 settled revision per
commit" guarantee applies to sequentially observed commits: each commit is made
only after the app has called `changed()` for the preceding one. Rapid
concurrent commits may be batched by the worker into a single evaluation cycle,
producing fewer than 1 revision per commit; this experiment does not exercise
that regime.

## Required evidence

- a compiling Cargo test target (`cargo test` passes; see test suite);
- a Bazel test target over the same sources (`BUILD.bazel` is present and
  structurally mirrors the Cargo target; executing it requires `bazel` with a
  writable install base, which is not available inside the sandbox used to
  develop this experiment — the file is not runtime-verified here);
- the small app-shaped example above;
- a revision trace naming captured Accounts and Events revisions;
- deterministic opening-race tests with recorded seeds (6 seeds: Accounts
  changes at seeds 1–3, Events changes at seeds 4–6);
- a dependency or mutation log proving owner-local writes;
- a short results table containing every metric above.

## Decision rule

This experiment answers one question: can the reactive `current()` +
`changed()` grammar sustain coherent, non-polling, owner-local composition for
this in-memory scope? It does not gate Publication work — Publications have
their own prerequisites that this experiment does not exercise (relay
acquisition, relay authentication, source state, routing, persistence).

All success criteria must hold and no failure criterion may be observed for the
grammar to be considered viable within this scope.

If all criteria pass: the reactive lifecycle and consumer grammar are validated
for this scope. The experiment does not validate Publications contributions,
relay qualification, incremental propagation, or the complete Query language.

If correctness passes but the app must understand intermediate Query nodes:
change the public Query composition before expanding its feature set.

If rebuilding Subscriptions requires historical notifications or copied owner
state: reject the architecture rather than adding recovery machinery.
