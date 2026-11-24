# An old question proposes a replacement for a settled retry rule

The consolidated questions propose giving up on a relay seven days after a post was queued,
counting across restarts and adding a new result. Pablo later said to give up locally only when
another relay has already accepted and the unreachable relay has had 20 real connection
attempts. The publication loop implements the latter condition. The roadmap still refers to
retry timing and what the app sees as one of its open questions. Those records can reopen a
settled behavior and add a clock or persisted deadline whose purpose the user never selected.
[Old question](../../docs/notes/open-questions.md#part-2-questions-for-him) ·
[Roadmap questions](../../docs/notes/roadmap.md#4-open-questions-only-the-user-can-answer) ·
[Current publication rule](../../docs/specs/publications.md#destinations-and-answers) ·
[Current send loop](../../crates/fava-publications/src/lib.rs)

**Advice.** Mark the seven-day option as an earlier proposal replaced by the current ruling.
If a specific question about display is still open, give it separate treatment. Earlier
evidence should explain the route to a decision without sending agents to replace it again.
