# Terminal example

## Ownership

- `fava-repl` owns input, scripts, bindings, variable lifetime, and display. Rust crates still own relay demand, publication, routing, event selection, and protocol behavior. [Entry point](../../../examples/fava-repl/src/main.rs) · [Binding root](../../../examples/fava-repl/modules/mod.rs) · [Consumer design](../../../docs/specs/e2e-apps.md#L3474-L3520)
- The [normal launcher](../../../examples/fava-repl/launch.sh) resolves runfiles and runs the binary. The [fixture launcher](../../../examples/fava-repl/with-relay.sh) uses the fixture supervisor for relay setup and cleanup.

## Design issues

- [The live query card reads back its own JSON projection](../findings/terminal/query-card-reads-back-its-own-json.md)
- [Four event-list paths repeat the same payload copy](../findings/terminal/event-list-bindings-repeat-deep-copies.md)
- [One traffic log can detach another log](../findings/terminal/traffic-logs-do-not-own-their-attachment.md)
- [Attaching a terminal widget also serializes its unused text result](../findings/terminal/attached-widgets-serialize-an-unused-result.md)
- [Interactive startup builds the command registry twice](../findings/terminal/terminal-startup-builds-the-command-registry-twice.md)
- [Opening one traffic frame copies the whole log](../findings/terminal/one-traffic-row-copies-the-whole-history.md)
- [The feed card copies history it will not draw](../findings/terminal/feed-card-copies-hidden-events.md)
- [Terminal bindings narrow two native counts](../findings/terminal/terminal-counts-have-a-smaller-range-than-rust.md)
- [Help omits an available traffic-log field](../findings/terminal/help-omits-readable-traffic-history.md)
