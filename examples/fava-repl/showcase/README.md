# Showcase scripts

Runnable `fava-repl` scripts, each in its own directory with a README that explains it. Each
builds its own `$fava`. Run one with (`--` is cargo's):

```sh
cargo run -p fava-repl -- ./examples/fava-repl/showcase/<slug>/<slug>.fava
```

At a terminal the statements run as if typed and leave you at the prompt; piped, they run as a script.

| Script | What it shows |
| --- | --- |
| [`relay-pool-states`](relay-pool-states/) | The relay pool going through connecting, connected, retrying and disconnected, counted live by the status bar chip `● 3 ◌ 1 ✕ 1 ○ 2`. |
