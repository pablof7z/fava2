# A misspelled delivery benchmark store is printed as if it ran

**Reproduced with the Bazel-built binary.** `fava-delivery-bench` documents `sqlite` and `memory` as its only store
arguments. It keeps the argument as an arbitrary string. Setup opens SQLite for `sqlite` and chooses
the memory store for every other string. Output prints the original name. A report can therefore
contain results labeled `sqllite` that actually came from memory, without a warning or error.
[Arguments](../../../../crates/fava-delivery-bench/README.md#L17-L23) ·
[Backend selection](../../../../crates/fava-delivery-bench/src/main.rs#L243-L277) ·
[Reported label](../../../../crates/fava-delivery-bench/src/main.rs#L446-L450) ·
[Argument read](../../../../crates/fava-delivery-bench/src/main.rs#L485-L497)

At `c64ee034`, the arguments `sqllite all 1 1 1` exited successfully and printed a row starting
`sqllite,all,1,`. The memory-store selection follows from the source branch above. This was a
smoke run, so its timings are not performance evidence.

**Advice.** Parse the choice once before creating the corpus and use that same choice to open and
label the store. An unknown name should end the run before it can produce a benchmark row.
