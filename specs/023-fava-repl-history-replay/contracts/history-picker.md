# Terminal Contract: History Picker

| Input | Result |
|---|---|
| Ctrl+R at the ordinary command prompt | Open `History regex:` and the newest-first history. |
| Type a regex | Show its matches. Invalid regex and empty results use the existing feedback. |
| Up / Down | Move the highlight within the visible list. |
| Right on a highlighted match with a nonempty query | Clear the query and jump to that entry in the complete history. |
| Left in the unfiltered view after Right | Restore the prior regex, its caret, and the original highlighted match. |
| Space when the query is empty | Toggle the highlighted entry. Show selected rows and `Commands` below the history list, ordered by when entries were added. |
| Space while editing a nonempty query | Insert a regex space. |
| Enter with added commands | Close the picker and submit the selected commands in displayed order through the current pane's ordinary command prompt. |
| Enter with no added commands and a highlighted entry | Recall that command for editing. |
| Esc / Ctrl-C | Close the picker, discard pending picks and restore the draft. |

Navigation keys in this table are unmodified.

After adding A, B and C, turning B off leaves A then C. Turning B back on produces A, C, B. Each submitted command uses its normal echo, history, evaluation and prompt behavior. Any command-owned input is handled before replay resumes at the ordinary prompt.
