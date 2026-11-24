# The build rules blur landing a step and proving it works

The verification spec calls three Bazel commands gates and says they “must pass on one tree.”
The repository rules say a temporarily broken build can be acceptable while coherent work lands.
The ledger also records a specific refactor during which the user allowed intermediate steps to
land before code compiled and asked for proof again once the whole change made sense. The checks
are useful, but the word “gate” can sound like a requirement for each intermediate commit. It
can also invite someone to point at that exception and present unfinished work as verified.
[Verification rules](../../docs/specs/verification.md#gates) ·
[Repository working rules](../../AGENTS.md#working-with-the-user) ·
[User decisions](../../docs/EXPLICIT_REQUIREMENTS.md#verification)

**Advice.** Say when these commands are evidence needed for a completion claim. State separately
that an intermediate step may land with a known failure when the user has accepted that working
mode. Record the exact failure and the missing proof instead of changing the public design or
keeping obsolete code to make an intermediate build green.
