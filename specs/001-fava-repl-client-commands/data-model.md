# Session state

| Owner | State |
| --- | --- |
| Interactive REPL session | Map from local alias to resolved handler file. One optional active mode with prompt, exit line, resolved send handler, captured arguments and attached live view. |
| Screen and line editor | Current draft and cursor. Lifetime of the on-screen view and redraw registration follows mode lifetime. |
| Transcript view | An owned non-clone group content subscription and its view of the collected events. |
| Showcase | Selected relay and group and the handlers that call the public group API. |

Entering captures the group and attaches the mode once. A send reads its captured context. Another mode cannot replace the active one. Exit detaches and disposes the view, drops the mode, and returns to the normal prompt. The transcript adapter owns disposal of its subscription and invokes the existing stop operation. Terminal shutdown follows the same teardown. Existing publications finish through their own lifecycle.
