# Several helpers repeat the same store that discards publications

**Confirmed duplication.** `event-samples` needs no publication history for its relay reads.
`fava-uniffi-bench` uses local publication to drive its feed but also needs no history saved by the
store. Both assemble `fava` with a type that returns an empty load and reports success while
discarding each save. `fava-follows`, `fava-profile`, and `fava` tests carry the same procedure
again. The type names vary. The load and save semantics do not.
[Read tool](../../../../examples/crates/event-samples/src/lib.rs#L459-L473) ·
[Binding benchmark](../../../../crates/fava-uniffi-bench/src/feed_rig.rs#L16-L26) ·
[fava-follows tests](../../../../crates/fava-follows/src/uniffi/tests.rs#L14-L24) ·
[fava-profile tests](../../../../crates/fava-profile/src/live_tests.rs#L13-L23) ·
[fava tests](../../../../crates/fava/tests/close_on_eose.rs#L21-L31)

The ordinary `fava-publications-store-memory` adapter is a distinct implementation. It retains
records during the process and clones each save. Using it in the benchmark would add work that the
existing test double intentionally omits. Test stores that simulate failure also have a different
job. [Memory adapter](../../../../crates/publications-store/memory/src/lib.rs#L23-L41)

**Advice.** Give this exact discard behavior one test-support implementation if the callers still
need it. Keep it out of the public application construction contract. Use an actual memory store in
tests that intend to prove remembered publication state.
