# The Swift feed benchmark loads notes through local publication

**Confirmed from source.** The Rust rig says it puts notes in the cache as if relays sent them.
It actually starts an application publication for every signed note, with no routers, and the feed
explicitly turns relay use off. Signature preparation happens before the timing starts. The
delivery clock therefore includes locally starting publications and the resulting Rust and Swift
work. It does not include receiving, verifying, or accounting for an event arriving from a relay.
[Rig and stated arrival](../../../../crates/fava-uniffi-bench/src/feed_rig.rs#L40-L91) ·
[Local feed and prepared batches](../../../../crates/fava-uniffi-bench/src/feed_rig.rs#L93-L111) ·
[Clock boundaries](../../../../crates/fava-uniffi-bench/Sources/crossing-bench/main.swift#L238-L256) ·
[Delivery timing](../../../../crates/fava-uniffi-bench/Sources/crossing-bench/main.swift#L294-L315)

The normal local publication path is a useful way to exercise real feed rows and the binding
boundary. Its arrival cost should not be compared to relay ingress without controlling which
path was measured. The later SwiftUI ID operations are stand-alone approximations that do neither
rendering nor scrolling, as their source shows.
[Benchmark descriptions](../../../../crates/fava-uniffi-bench/README.md#L31-L46) ·
[ID comparison loops](../../../../crates/fava-uniffi-bench/Sources/crossing-bench/main.swift#L258-L292)

**Advice.** Name the stimulus as a local publication and keep the measurement attached to that
result. Introduce a relay-arrival measurement only if a decision requires separating that cost.
