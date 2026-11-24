# Relay state wakes readers while holding state locks

**Source-confirmed boundary risk.** `fava-live::Value::set` can run the reader's waker inline.
`fava-relay-pools` calls it while holding the lock that serializes relay creation.
`fava-relay` does the same while publishing request and send progress under its state locks.
A reader whose waker asks for another relay from the same pool can try to take the same lock
before the first call releases it. The ordinary scheduler need not do that, and this audit
did not observe a stalled app.
[Live notification](../../../../crates/fava-live/src/lib.rs#L400-L420) ·
[Pool writer](../../../../crates/fava-relay-pools/src/lib.rs#L108-L127) ·
[Request progress](../../../../crates/fava-relay/src/requests.rs#L165-L191) ·
[Send attempts](../../../../crates/fava-relay/src/relay.rs#L1111-L1120) ·
[Request snapshot](../../../../crates/fava-relay/src/relay.rs#L912-L928)

**Advice.** Publish each new snapshot while the state transition is serialized, then release
the owner lock before notifying readers. `fava-live` already provides that split with
`set_notify_later`, and `fava-routing` uses it. This calls for applying the existing ownership
rule, without inventing another queue or worker.
[Deferred notifications](../../../../crates/fava-live/src/lib.rs#L413-L452) ·
[Existing use](../../../../crates/fava-routing/src/lib.rs#L350-L383)
