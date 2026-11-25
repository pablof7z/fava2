# Feature brief: Reusable profile command in fava-repl

**Status**: Approved for implementation

## Requested

Pablo asked where commands useful to multiple showcases should live and offered a profile editor
as the first example:

> I'm thinking of a `/profile` command that publishes a kind:0 for example

> ideally with the possibility to use up/down to navigate, or tab/shift+tab through the fields and hitting enter to publish it

He showed `/profile` opening Name and Bio inputs, and `/profile name=my-name some-field=some-value`
publishing immediately. This is the current Codex conversation. The example is an input to
planning.

## Outcomes

- A showcase can opt into the same profile command as another showcase and can discover it in
  the regular prompt's `/help`.
- The command can edit a profile in one form with keyboard navigation or submit explicit
  fields without opening the form. Both paths use the current account and the same kind-0
  publishing operation.
- A partial edit preserves unrelated fields and tags. The terminal reports cancellation,
  publication status and errors in terms the operator can act on.

The NIP-29 showcase is one possible consumer. Group chat behavior, default startup commands,
and the routing policy for all other events are outside this proposal.
