# Delivery reconsiders every target after each answer

After signing, the publication task runs `start_sends` at the top of each loop. A relay answer,
a late answer after releasing a send, or a change in routing can return it to the top. The method
reads a current receipt, walks all targets without a recorded answer, and checks a second set of
relays already started. After the first dispatch only a new destination needs a new send. A
publication with a fixed list of N unanswered targets can therefore repeat the dispatch walk
for every one of N replies, even when there is no new delivery work. The records and the per-run
set represent different facts. The repeated join of both is the cost under review.
No run measured an allocation or timing threshold. [Delivery loop](../../../../crates/fava-publications/src/lib.rs#L985-L1077) ·
[Dispatch walk](../../../../crates/fava-publications/src/lib.rs#L1167-L1198) ·
[Per-result progress direction](../../../../docs/specs/publications.md#L1742-L1747)

**Advice.** Start initial work when signing completes. Start work for newly added destinations
when a route changes. Preserve live routing before signing, first replies, and the independence
of slow relays. Keep the general scan only if the small-scale work is cheaper than an explicit
list of new targets.
