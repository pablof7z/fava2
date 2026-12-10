# Tasks for fava-repl history replay

Use the [specification](spec.md), [plan](plan.md), and [terminal contract](contracts/history-picker.md). Run each story's terminal regression before and after the implementation.

## Phase 1. Setup

- [X] T001 Confirm the existing terminal coverage and establish a baseline with `tools/bazelw test //examples/fava-repl:history_terminal --test_output=errors` for `examples/fava-repl/tests/history-terminal.py`.

## Phase 2. Foundation

Use the existing prompt, history storage, and PTY test target. The two stories require no shared setup changes.

## Phase 3. User Story 1 (P1). Jump to the surrounding history and return

**Independent check.** Filter to two results, highlight the older match, and jump to it in the full list. Move to a neighboring non-match, then return to the original regex, caret, and highlighted match.

- [X] T002 [US1] Add the jump and return scenario to `examples/fava-repl/tests/history-terminal.py`. Check the highlighted occurrence in both views and preserve the existing recall and cancellation checks.
- [X] T003 [US1] Implement Right and Left in `examples/fava-repl/src/entry.rs` per the [data model](data-model.md) for `Open picker.query editor`, `Open picker.resulting history indices`, `Open picker.current highlight`, `Open picker.optional saved query editor and highlighted history index`, and `History.index`. Verify US1 with `//examples/fava-repl:history_terminal`.

## Phase 4. User Story 2 (P2). Run the remaining selected commands in toggle order

**Independent check.** Open unfiltered history and select A, B, and C in an order different from their stored positions. Remove B. Check the marks and the preview, then prove C reads a binding set by A and B never runs. Also prove a running command can receive its own input before the next selected command runs.

- [X] T004 [US2] Add the ordered-selection and replay scenario to `examples/fava-repl/tests/history-terminal.py`. Exercise full multiline command text, cancellation, and a command-owned input prompt before replay resumes.
- [X] T005 [US2] Implement toggling, marks, and the ordered preview in `examples/fava-repl/src/entry.rs`. Use the [data model](data-model.md) for `Open picker.ordered selected history indices` and `History.index`. Preserve regex spaces while the query is nonempty and discard selections on picker cancellation.
- [X] T006 [US2] Implement Enter's ordered replay handoff in `examples/fava-repl/src/entry.rs` and `examples/fava-repl/src/screen.rs`. Use the [data model](data-model.md) for `History.full command text` and `Pending replay.ordered complete command texts`. Submit through the originating pane one ordinary prompt at a time, before ordinary typeahead. Keep command-owned input independent and retain single-entry recall when the selection is empty.
- [X] T007 [US2] Fit the preview above the query in the inline and split-pane layouts in `examples/fava-repl/src/entry.rs` and `examples/fava-repl/src/screen.rs`. Keep the highlighted row visible when the menu has room and summarize preview overflow without dropping selections. Verify US2 with `//examples/fava-repl:history_terminal`.

## Phase 5. Documentation and verification

- [X] T008 Update the history controls in `examples/fava-repl/README.md` and mark the delivered behavior in `docs/specs/e2e-apps.md`.
- [X] T009 Run the Rust and terminal checks in `specs/023-fava-repl-history-replay/quickstart.md` and verify the full keyboard flow.

## Dependencies and delivery

- T001 precedes both stories. US1 is the smallest usable increment. Finish and verify US1 before US2 to avoid concurrent edits to the picker and its PTY test.
- US2 can be exercised without jumping. T005 establishes selection and its presentation. T006 submits the resulting batch. T007 fits the shared rendering into both layouts.
- Finish T008 and T009 after both stories. The baseline, each story, and the final check have separate pass criteria.
- Work on the terminal assertions and the product code uses different files in each story. Run the new assertion on the baseline before changing behavior. Keep the two stories sequential because they modify the same files.
