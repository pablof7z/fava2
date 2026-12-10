# Validate History Replay

From the repository root, run the focused PTY test after implementation.

```sh
tools/bazelw test //examples/fava-repl:tests //examples/fava-repl:history_terminal --test_output=errors
```

For a manual terminal walkthrough, start an isolated session.

```sh
history_state=$(mktemp -d)
XDG_STATE_HOME="$history_state" tools/fava-repl -c /dev/null
```

Enter these commands in order.

```text
print!("match", "-older")
$history_replay = "from-A"
print!("skip", "-B")
print!($history_replay, "-then-C")
print!("match", "-newer")
$history_replay = "reset"
```

1. Press Ctrl+R, type `match`, then press Down to highlight the older match. Press Right. The query is empty and the older match is highlighted among all entries.
2. Move to a neighboring row and press Left. The `match` query and older match highlight return.
3. Press Right again. Use Up and Down to find the binding command (A), the `skip` command (B), and the print that uses the binding (C). Press Space on A, B and C in that order. Verify their markers and the order in `Added commands`.
4. Press Space on B again. Check that the preview shows A then C. Press Enter. The command that sets the binding is submitted first and the next prints `from-A-then-C`. B does not execute.
5. Open Ctrl+R again. Recall a single result with Enter, edit it and submit it. Open the picker on a draft, toggle a command, then press Esc. Check that the draft returns and that a fresh picker starts with an empty selection.

See the [terminal contract](contracts/history-picker.md) for keys and the [data model](data-model.md) for state transitions.
