# One routing answer is saved in two parts

A router can report its last relays and say discovery is finished in the same answer.
`fava-publications` first saves the added destinations, releases the records lock and wakes
progress readers. It then takes the lock again and saves the completion flag. A reader or a
reopened store can therefore see new destinations paired with the old completion flag. For
example, if the second save fails, the first save can reopen with all destinations and route
again. The first write can also be identical to the previous one when the router reports only
completion. [One route snapshot](../../../../crates/fava-publications/src/lib.rs#L1145-L1165) ·
[Each save wakes separately](../../../../crates/fava-publications/src/lib.rs#L777-L835) ·
[One source reports destinations and completion](../../../../docs/specs/publications.md#L1819-L1832)

**Advice.** Apply the new destinations and completion from one route snapshot in one publication
change. Keep earlier answers usable while discovery is genuinely unfinished. This is a separate
issue from [routers that mark a still-growing result complete](../../../connections-and-delivery/a-running-publication-can-miss-new-relays.md).
