# Data and ownership

| Data | Owner and lifetime |
| --- | --- |
| Declaring source and resolved handler | The REPL stores a real path or bundled key. The command bundle declares one alias, description, and argument mode. Registration lasts for the loaded client session. |
| Profile edit | One active account and the best known profile snapshot when the edit opens. Use one scoped read to resolve the starting snapshot and release it when that snapshot is selected. |
| Form | An ordered list of field keys, labels and starting values. The screen keeps draft text and focused field until Enter or cancellation. |
| Patch | A map of supplied field keys to text. Inline arguments supply the map directly. The form only includes edited fields. The draft owner updates only those keys, including custom keys. |
| Publication | An ordinary publication ID and its existing live state. The publication service continues delivery after the editor closes. |

A known profile can be edited immediately. With no
known profile, the read starts loading and can resolve to a first profile or a completed empty
lookup. A route or relay failure is a separate outcome. A missing profile may become a new draft
only after the selected read completes empty. A change of active account during an edit ends
the attempt and asks the operator to reopen it for that account.

On submission, apply the patch to the profile selected when the edit opened. An unchanged or
cancelled form produces no publication. Explicit empty text clears the displayed text as a string
value. Omitted keys keep their prior values. The publication view distinguishes an enqueued
operation from a relay-confirmed acceptance.
