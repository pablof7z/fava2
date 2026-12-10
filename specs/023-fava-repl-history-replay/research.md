# Research: fava-repl History Replay

## Jump and return

**Decision.** Keep one return point with the original query editor and highlighted history index. Resolve the index in the appropriate list when switching views.

**Rationale.** `Search` in [entry.rs](../../examples/fava-repl/src/entry.rs) already maintains newest-first matches as indices into the oldest-first history. A match's row number can change when the filter clears. The index identifies the same occurrence in both views, and retaining the query editor preserves its caret.

**Alternatives considered.** Matching the command text can jump to a different occurrence. Using a stack of filters adds navigation beyond the single return operation.

## Toggle order and display

**Decision.** Store selected indices in order of addition. Derive row markers and the preview from this one list. Render the preview above the query in the shared entry renderer.

**Rationale.** [history.rs](../../examples/fava-repl/src/history.rs) stores complete statements and can hold repeated text in different positions. One ordered list provides identity and execution order, stays valid while the search changes, and makes removal compact the remaining commands.

**Alternatives considered.** Sorting selected rows by history position loses toggle order. Keeping preview text or marker state separately requires synchronizing it with the list.

## Sequential submission

**Decision.** Transfer the selected command texts to the owning pane. Submit each through the existing input path as the session asks for its next ordinary command.

**Rationale.** [screen.rs](../../examples/fava-repl/src/screen.rs) has one reply per prompt and already handles echo and history recording. [run.rs](../../examples/fava-repl/src/run.rs) evaluates each reply before the next prompt. Draining at ordinary prompt requests gives earlier commands a chance to change bindings and leaves forms, passwords, answers and literal modes available for their own input.

**Alternatives considered.** Joining selected lines into one statement can change parsing and reporting. Sending commands concurrently loses ordering. Pasting them as synthetic keystrokes can answer a prompt raised by an earlier selection.

## Validation

**Decision.** Extend [history-terminal.py](../../examples/fava-repl/tests/history-terminal.py) and keep its existing recall checks.

**Rationale.** It already drives Ctrl+R at a real PTY with an isolated state directory. New coverage needs to observe both the picker and command effects, including selection in an order different from storage order and full multiline replay.

**Alternatives considered.** Entry-only tests can verify state transitions but cannot cover dispatch through consecutive prompt requests.
