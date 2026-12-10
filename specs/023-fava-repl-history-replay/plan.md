# Implementation Plan: fava-repl History Replay

**Branch** `023-fava-repl-history-replay`

**Date** 2026-12-10

**Spec** [History replay](spec.md)

## Summary

Extend the Ctrl+R picker with a reversible jump from a regex match to its position in the full history. The picker owns a list of selected history entries in toggle order. Enter hands their text to the active pane, which submits one command per ordinary prompt through the existing interactive path.

## Technical Context

| Area | Context |
|---|---|
| Language | Rust 2024, Rust 1.99.1 toolchain |
| Dependencies | Existing `regex`, `crossterm`, `ratatui`, `ratatui-textarea` and Tokio |
| Storage | Existing JSONL history through `History`. Picker state and pending replay live in memory. |
| Validation | Existing Bazel Rust tests and Python PTY target `//examples/fava-repl:history_terminal` |
| Platform | Interactive terminals supported by `fava-repl`, with shared entry rendering for inline and split panes |
| Scope | Picker navigation and replay within one pane and one session |
| Performance | A jump uses the highlighted history index. Rendering derives the visible rows from existing history and selection state. |

## Constitution Check

| Principle | Design |
|---|---|
| Human decisions govern behavior | [A150](../../docs/specs/e2e-apps.md#assumptions) preserves the request and identifies the interpretation of the contradictory removal example. |
| One owner per concern | `History` owns records. The entry owns navigation and toggle order until Enter. The pane owns pending input after Enter. |
| One way to do a thing | Both typed and replayed commands use the pane's ordinary submission path and the existing run loop. |
| Smallest sound design | One saved filter and highlight, one ordered selection, and a per-pane handoff through ordinary input. The change is available by default. |
| Clean breaks | The existing search handler and shared renderer take on the new behavior directly. The history file needs no migration. |

All five gates apply to the initial proposal and pass on recheck. The [research](research.md) verifies that normal prompt requests provide the sequential boundary, and the [data model](data-model.md) assigns each state to one owner.

## Project Structure

| Path | Responsibility |
|---|---|
| `examples/fava-repl/src/entry.rs` | Own search state, key handling, selection marks and ordered preview. Return selected commands at commit. |
| `examples/fava-repl/src/screen.rs` | Allocate picker space in the existing layout. Keep the pending commands in the originating pane and submit one per ordinary prompt. |
| `examples/fava-repl/src/history.rs` | Supply stable in-session entries and retain existing storage behavior. |
| `examples/fava-repl/src/run.rs` | Consume a command per ordinary prompt, preserving sequential evaluation. |
| `examples/fava-repl/tests/history-terminal.py` | Exercise jump, restoration, toggle order and replay at the terminal. |

## Implementation Shape

1. Save the original query editor and highlighted history index on Right. Show the empty query and derive the visible full-history position from that index. Restore the saved query and highlight on Left.
2. Keep ordered history indices with the picker. Derive row marks and the preview from this list. Keep the query and current result usable on short panes. Fit the ordered preview to the available space and indicate additional selections when the preview cannot show every command.
3. On Enter with picks, resolve them to complete command texts before submission can append to history. The pane submits the first command immediately and drains the rest through ordinary prompt requests. Give pending replay priority over buffered keys at ordinary prompts. Interactive prompts owned by a running command still receive their own input.
4. Verify the [terminal contract](contracts/history-picker.md) via the existing history test target and the [interactive walkthrough](quickstart.md).
