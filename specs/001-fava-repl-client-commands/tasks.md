# Tasks: Interactive clients in fava-repl

## Setup

- [X] T001 Review the accepted [plan](plan.md), [contract](contracts/client.md), and [repository constitution](../../.specify/memory/constitution.md) in a dedicated worktree.

## Reusable commands

- [X] T002 [US1] Register startup aliases and resolve declaring-file-relative handlers in `examples/fava-repl/src`. Reuse typed positional arguments, executor, and diagnostics.
- [X] T003 [US1] Verify terminal command scope, discovery, collision handling, and typed arguments.

## Live conversation

- [X] T004 [US2] Add one active mode with a literal editor, captured handler context, exit, and teardown in `examples/fava-repl/src`.
- [X] T005 [P] [US2] Render a browsable live transcript and stop the owned subscription in `examples/fava-repl/modules/fava`.
- [X] T006 [US2] Verify live arrivals while editing, literal sends, and transition back to ordinary REPL input.

## Showcase

- [X] T007 [P] [US3] Ship a NIP-29 client in `examples/fava-repl/showcase/simple-groups-chat` using the public bindings.
- [X] T008 [US3] Verify group discovery and management and two-way chat through the normal launcher with independent clients.

## Delivery

- [X] T009 Reconcile the product spec and document actual user-facing behavior in `docs/specs/e2e-apps.md` and `examples/fava-repl/README.md`.
- [X] T010 Run the fava-repl Bazel suite, review the diff, and merge the verified change into `master`.

T002 and T004 share the command evaluator. T005 and the showcase files in T007 can be developed in parallel. T003, T006, and T008 verify the integrated command and terminal paths before T010.
