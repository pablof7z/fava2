# Reopening schedules work for finished receipts

`start_delivery` starts a task for every record loaded from the store. The batch includes stopped
publications and signed publications whose routing and answers are complete. Stopped tasks leave
at once. Completed signed tasks take a snapshot, clone the event, make a retry signal and find
zero sends. Both enter and leave the shared runner map. The JSON adapter deletes completed
records, so this primarily affects stores that keep finished receipts. The in-memory adapter can
do so when the app reopens from the same store handle. The user-approved behavior keeps old
receipts inspectable and resumes missing work. Existing tests demonstrate no connection opens
for the terminal case. They do not require spawning its empty task.
[Startup and task registration](../../../../crates/fava-publications/src/lib.rs#L551-L581) ·
[Runner work and exit](../../../../crates/fava-publications/src/lib.rs#L887-L1003) ·
[Memory adapter](../../../../crates/publications-store/memory/src/lib.rs#L23-L41) ·
[Terminal retention rule](../../../../docs/specs/publications.md#L1535-L1542)

**Advice.** Use the existing terminal-state test before registering resumed work. Keep reads of
finished receipts and preserve handling of a factual late answer.
