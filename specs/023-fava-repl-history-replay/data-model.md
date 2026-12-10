# Data Model: fava-repl History Replay

| State | Owner | Contents and lifetime |
|---|---|---|
| History | Existing `History` | Append-only records in session order. Index identifies an occurrence while the picker is open. Each record contains the full command text. |
| Open picker | Existing entry search | Query editor, resulting history indices, current highlight, optional saved query editor and highlighted history index, and ordered selected history indices. |
| Pending replay | Originating pane | Ordered complete command texts resolved when the picker commits. Consume one per ordinary prompt. The queue lives with the pane and is dropped when its session ends. |

## Transitions

| Action | Result |
|---|---|
| Ctrl+R at the command prompt | Open with an empty query and no added commands. |
| Edit the query | Recompute match rows. Added commands retain their indices and order. |
| Right on a filtered match | Save the query editor and highlighted occurrence. Switch to all entries with that occurrence highlighted. |
| Left from the unfiltered jump | Restore the saved query and highlight and consume the return point. |
| Space on a row with an empty query | Append an unselected index or remove a selected index. |
| Enter with selections | Resolve complete command text in order and hand it to the pane. Close the picker. |
| Enter without selections | Recall the highlighted command into the editor. |
| Esc or Ctrl-C | Close the picker and return to the existing draft. |

A selected index appears once in the list. Equal command text at different indices represents different occurrences. A missing highlight leaves jump, toggle, and single-entry recall inactive. Rendering may shorten a preview to fit the pane. Replay resolves the complete history entry.
