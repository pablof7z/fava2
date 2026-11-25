# Sending copies the event once per destination

The receipt holds a shared event, but delivery clones it at startup, when returning the newly signed
event, and for each destination. `fava-relay` already retains an immutable event per active ID. Copy
counts came from source; latency was not measured.

Share one signed event through delivery until encoding. Keep the original pre-signing route
snapshot.

[Signing result](../../../../crates/fava-publications/src/lib.rs#L1099-L1132) ·
[Destination dispatch](../../../../crates/fava-publications/src/lib.rs#L1167-L1198) ·
[Relay owns pending wire work](../../../../crates/fava-relay/src/relay.rs#L582-L620) ·
[Route snapshot copy](../routing/publication-route-copies-its-existing-snapshot.md)
