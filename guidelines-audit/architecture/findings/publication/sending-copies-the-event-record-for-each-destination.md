# Sending copies the event once per destination

The publication record already holds a shared immutable event. If it is signed when delivery
starts, `signed_event` copies the whole event. When a signature arrives later, the owner copies
the old event to attach the signature, then copies the signed event again to retain it in the
record and return a send value. Each destination is handed another whole copy. `fava-relay`
retains an immutable event per active event ID and reads it for a wire write. Routing was found
to make a separate copy on the same path. This review established the copies from source and did
no allocation or throughput measurement. [Signing result](../../../../crates/fava-publications/src/lib.rs#L1099-L1132) ·
[Destination dispatch](../../../../crates/fava-publications/src/lib.rs#L1167-L1198) ·
[Relay owns pending wire work](../../../../crates/fava-relay/src/relay.rs#L582-L620) ·
[Route snapshot copy](../routing/publication-route-copies-its-existing-snapshot.md)

**Advice.** Retain one immutable signed event after signing, and compare whether each sender can
use a shared reference until encoding. Keep signing's replacement event distinct from the
earlier fixed route snapshot. Avoid another event type just to carry it across this boundary.
