# Implementation Plan: Interactive clients in fava-repl

- **Status**: Proposed design
- **Date**: 2026-11-24
- **Spec**: [Interactive clients in fava-repl](spec.md)

Add explicit slash commands backed by ordinary `.fava` files, and one terminal mode with its own prompt, literal input and live view. Load the client as an ordinary startup showcase. The REPL owns dispatch, editing, live rendering and mode lifetime. The showcase owns the command meanings, selected group and presentation. `fava-simple-groups` supplies group operations.

## Technical context and constitution check

Use Rust 2024, the existing `fava-repl` executable, its terminal frontend and Bazel targets. Keep the change within `examples/fava-repl`. Registration and mode state live in the REPL session. Group scope is resolved by `fava-simple-groups`, and signing and publication use their existing paths. A single shared evaluator runs all command files. Script syntax and local alias scope are numbered proposals below. The historical [one-meaning ruling](../../docs/specs/e2e-apps.md#L2245-L2261) applies to shared commands.

## Implementation order

1. **Register commands and reuse execution.** Add `command!` to the existing macro parser and evaluator. Retain the declaring file's real path separately from its diagnostic label. Resolve handler paths relative to the declaring file. Extract execution of a resolved script and typed values from [Engine::run_command](../../examples/fava-repl/src/engine.rs#L1467). Dispatch aliases from the terminal prompt in [run.rs](../../examples/fava-repl/src/run.rs#L77). Resolve standalone variable arguments with the engine's existing value rules.
2. **Add one active mode to the prompt loop.** The active mode supplies a prompt, a line handler, its captured arguments, a live view and an exit line. Extend the existing [line request](../../examples/fava-repl/src/console.rs#L89) and [editor policy](../../examples/fava-repl/src/entry.rs#L204) for literal input. The mode captures the selected group at entry. A normal client command can enter the mode. The generic exit line returns control to the prompt loop. On entry, clear widget focus and disable [widget actions](../../examples/fava-repl/src/screen.rs#L1121-L1141) that submit synthetic REPL commands through the editor. They resume when the mode ends. [State and teardown](data-model.md)
3. **Display one live transcript.** Add a transcript view to the existing event subscription binding in `modules/fava`. The view owns its subscription and presents readable author and content rows from the current collection, ordered by event time with recent rows in view and older retained rows accessible using the screen's viewport. Draw through the existing [screen wake path](../../examples/fava-repl/src/screen.rs#L1280). Several events can arrive in one wake. The screen renders the collection and keeps the active draft and cursor. A publication contributes a line when the same observation path shows it.
4. **Build one NIP-29 showcase.** Its startup file registers the commands. The selected relay goes into real scoped operations. Create, join and invite call [group bindings](../../examples/fava-repl/modules/fava_simple_groups/README.md). The chat handlers use the public subscription and publication operations and choose kind 9 in the example. [Terminal validation guide](quickstart.md)

## Decisions proposed for review

1. The explicitly launched client supplies local aliases. The REPL owns reserved shared commands, including the user’s `/event` example. An ordinary session has the ordinary REPL vocabulary.
2. One mode may be active. Its handler and transcript use a group captured on entry. Other client commands resume after exit.
3. Chat uses a live view of events. The existing screen continues to own the editor and redraws.

The [authoring contract](contracts/client.md) includes the script sketch. [Design trade-offs](research.md) records the alternatives. Reconcile the terminal section of the product spec with the agreed contract before implementing.
