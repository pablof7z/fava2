# Unchanged relay requests still rebuild status

**Confirmed unnecessary work.** `Requests::place` explicitly returns early when a retained
request has the same filters. Its caller still constructs a new status list for every wire
request, including fresh IDs and copies of filters, then compares that entire list with the
current snapshot. The outer `Req::set_filters` still wakes the task, which walks pending work
on the connection.
[Equal-filter check](../../../../crates/fava-relay/src/requests.rs#L351-L365) ·
[Status construction and caller](../../../../crates/fava-relay/src/relay.rs#L904-L949) ·
[Public update](../../../../crates/fava-relay/src/relay.rs#L198-L218) ·
[Task wake handling](../../../../crates/fava-relay/src/relay.rs#L1019-L1044)

**Advice.** Carry the unchanged result back to where status and wire work are signaled so an
equal filter performs neither. Keep the published snapshot in the wire owner, with real
status changes in mutation order. The audit did not
measure how much time this costs.
