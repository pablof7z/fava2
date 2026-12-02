# e2e-support

Shared launcher for disposable local relays and a Blossom server. `fava-repl` and the Swift
app-flow tests use it to start fixtures, wait for their bound addresses, and clean up processes
when the run ends. [Launcher and profiles](live/README.md).

Bazel target `//fixtures/e2e-support:ordinary-checks` checks the relay and launcher lifetime.
