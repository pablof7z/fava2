# Feature Specification: fava-repl History Replay

**Feature branch** `023-fava-repl-history-replay`

**Created** 2026-12-10

**Status** Draft

**Product source** [End-to-end apps](../../docs/specs/e2e-apps.md#jumping-through-and-replaying-prompt-history)

## Jump between matches and surrounding history

At the ordinary prompt, press Ctrl+R and type a regex. Up and Down move across matches. Right opens the whole history at the highlighted match and clears the query. Left restores the query and the previously highlighted match after browsing neighboring entries.

**Acceptance scenario.** With two matches separated by other commands, highlight the older match and press Right. The query becomes blank, the same history entry stays highlighted, and Up or Down can reach the neighboring non-match. After moving, press Left and verify the original query and highlight return.

## Run selected commands in the order added

With an empty query, Space toggles the highlighted history entry. Selected rows carry a visible mark. The `Added commands` area above `History regex:` shows the commands in execution order. Enter runs the selected commands in the current session, in that order.

**Acceptance scenario.** Toggle A, B and C in a different order from their history positions. Untoggle B. The list shows A followed by C, then Enter runs A followed by C. Use a command for C that reads a binding set by A to verify that the two run in the same session and in the shown order.

## Requirements

- **FR-001** Ctrl+R opens the history picker. Up and Down navigate the current results.
- **FR-002** Right on a highlighted regex result clears the filter and highlights that exact entry in the complete history. Left from the resulting unfiltered view restores the prior query and highlight.
- **FR-003** Space with an empty query adds or removes the highlighted entry. The picker marks selected rows and shows the ordered `Added commands` above the query.
- **FR-004** Enter with a selection submits every remaining selected command in the order shown, as individual interactive commands.
- **FR-005** Keep single-entry recall with Enter when the selection is empty and preserve the draft on picker cancellation, as specified by [A140](../../docs/specs/e2e-apps.md#assumptions).

## Assumptions

[A150](../../docs/specs/e2e-apps.md#assumptions) records the interpretation of the example and the behavior of retained selections, cancellation, and replay across command-owned input.
