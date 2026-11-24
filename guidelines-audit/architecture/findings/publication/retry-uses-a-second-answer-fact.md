# Retry can use an acceptance the publication did not record

`fava-publications` stores each relay's first answer. Its delivery task also keeps a separate
boolean that decides whether to give up on a slow destination after twenty connection attempts.
The task initializes the boolean from the record, then sets it on each accepted wire answer,
even when the first-answer rule left an existing refusal unchanged. The public `answer` method
can record a genuine first acceptance after the task started without updating the boolean.
With both public manual and automatic input, the retry decision can disagree with the receipt
in either direction. The source establishes the split. Normal `fava` wiring only uses the
automatic path, and this review did no constrained runtime reproduction of the mixed calls.
[First-answer rule](../../../../crates/fava-publications/src/lib.rs#L719-L746) ·
[Flag initialization](../../../../crates/fava-publications/src/lib.rs#L982-L994) ·
[Wire answer](../../../../crates/fava-publications/src/lib.rs#L1080-L1097) ·
[Give-up rule](../../../../crates/fava-publications/src/lib.rs#L1201-L1219)

**Advice.** Let retry follow the same accepted-answer fact exposed in the receipt. A wake or
cached result is useful only if it is derived in the same committed change. Decide what job
the manual public answer path serves alongside automatic delivery.
