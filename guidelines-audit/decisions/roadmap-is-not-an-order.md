# The entry rules give the roadmap too much authority

The repository introduction sends agents to the roadmap and capability notes for what Pablo
wants built and in what order. The roadmap itself says its sequencing is an agent proposal.
It tells a reader to build signing through the since-removed `fava-accounts` crate and lists
an earlier form of `Fava::builder` as the settled constructor. Current code instead exposes
`Fava::new`. An agent asked to take the next task could revive a discarded assembly pattern.
[Entry rules](../../AGENTS.md) · [Proposed steps](../../docs/notes/roadmap.md#3-proposed-order-of-work-proposals-not-his-words) ·
[Current construction](../../crates/fava/src/lib.rs) ·
[Signer ownership](../../docs/specs/signer.md)

**Advice.** Describe the roadmap at the entry point as dated planning evidence. Remove proposed
steps whose premise has been replaced, keeping their history where it explains a later decision.
Give unfinished work a pointer to the owning specification. Keep any new ordering clearly marked
as advice until Pablo has made that choice.
