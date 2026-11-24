# Feature Specification: Interactive clients in fava-repl

- **Status**: Draft for review
- **Source**: [Pablo's example](../../.specify/assessments/fava-repl-client-commands/intake.md)

## User scenarios

1. Given a loaded group showcase, I can select a relay, list its groups, create or join a group, and pass a public key stored in `$alice` to a command. An ordinary REPL assignment or expression still works at the prompt.
2. Given a selected group, I can enter chat and see `groupid> `. Enter submits my line. A message from another participant appears while I type and my draft and cursor stay intact. Leaving chat restores the same REPL session and ends the chat read.
3. I can author this client as a showcase. The same terminal capabilities are available to another showcase.

## Functional requirements

- A loaded client can expose slash commands backed by its own scripts and pass ordinary REPL variables to them without losing their types.
- Shared commands retain their meaning. Normal REPL evaluation and variables are available after leaving chat.
- During chat a bare line is message text, including characters that the grammar treats specially. Messages become visible without a refresh action. Send and receive use the same group.
- A successful exit restores the prompt and ends the mode's live read. A send-handler error is visible and the user can still leave.

## Success criteria

- A group showcase can complete relay selection, discovery, joining and a two-way chat with an independent participant through the ordinary terminal entry point.
- A typed public key reaches the client handler from a REPL variable.
- A batch of messages arriving while a draft is being edited updates the transcript without losing or submitting the draft. Retained rows can be reviewed even when a batch exceeds the viewport. After exit the group subscription is stopped.

## Assumptions

The NIP-29 workflow and spellings are the example the proposal uses. The showcase maps `/invite $alice` to membership assignment as a proposed interpretation. Invite-code creation and delivery are a different workflow.
