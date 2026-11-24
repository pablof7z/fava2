# A publication callback can block its own reader

`fava-publications` invokes its event, stop and intended-relay callbacks while holding the same
records lock that `publication(id)` needs. The public registration methods accept arbitrary
consumer code. A consumer that reads an already-known publication from its event callback
blocks on the lock held by the call that invoked it. A bounded run through the public interface
observed the callback begin and then fail to return from the read. The ordinary `fava` wiring
queues the notification to `fava-events` and does not perform this read synchronously. The
existing reentry test exercises a separate progress wake that runs after unlocking.
[Record lookup and admission](../../../../crates/fava-publications/src/lib.rs#L690-L717) ·
[Callback invocation](../../../../crates/fava-publications/src/lib.rs#L807-L884) ·
[Progress reentry test](../../../../crates/fava-publications/src/lib.rs#L1374-L1445) ·
[Event worker handoff](../../../../crates/fava-events/src/lib.rs#L125-L156)

**Advice.** Choose whether these are assembly-only handoffs or callbacks for arbitrary callers.
Expose the narrow, ordered event-worker handoff for assembly. If general callbacks have a
current use, preserve transition order while running caller code outside the records lock.
