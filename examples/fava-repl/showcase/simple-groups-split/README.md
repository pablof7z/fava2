# Split-screen NIP-29 group chat showcase

Runs **Alice** and **Bob** side by side as two independent `fava-repl` sessions (each loading [`simple-groups-chat`](../simple-groups-chat/simple-groups-chat.fava)) against a single disposable relay, with a narrator coordinator pane at the top.

## Run

```sh
tools/fava-repl examples/fava-repl/showcase/simple-groups-split/simple-groups-split.fava
```

## Controls

- `Enter` (in Coordinator): advance to the next step
- `Ctrl+O` or `Alt+Left` / `Alt+Right`: switch keyboard focus between Coordinator, Alice, and Bob
- `Alt+Down`: focus a pane's status bar widgets
- `PageUp` / `PageDown`: scroll a pane's `/chat` transcript
- `Ctrl+D`: close the focused child pane, or exit cleanly from Coordinator and stop the disposable relay
