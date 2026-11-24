# Releasing one request wakes the relay twice

**Confirmed duplicate procedure.** The `Req` destructor calls `detach_demand`. That function
updates the holder list, republishes its result and wakes the relay task to send a close or start
combining requests. The destructor then wakes the same task again, although no more state changed.
The task can combine consecutive notifications, so two calls do not always cause two passes.
[Destructor](../../../../crates/fava-relay/src/relay.rs#L220-L224) ·
[Detachment](../../../../crates/fava-relay/src/relay.rs#L904-L910) ·
[Task wake handling](../../../../crates/fava-relay/src/relay.rs#L1019-L1044)

**Advice.** Let one owner signal the result of detaching. The destructor already delegates the
transition, and has no additional decision that needs its own wake.
